import { rgbaToThumbHash, thumbHashToDataURL } from "thumbhash";
import { core } from "./core";

const MAX_EDGE = 2048;

export type StoredImage = { hash: string; w: number; h: number; th: string };

function b64(bytes: Uint8Array) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s);
}

export function thumbUrl(th: string | null | undefined) {
  if (!th) return "";
  try {
    const bin = atob(th);
    const arr = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
    return thumbHashToDataURL(arr);
  } catch {
    return "";
  }
}

function canvas(w: number, h: number): OffscreenCanvas | HTMLCanvasElement {
  if (typeof OffscreenCanvas !== "undefined") return new OffscreenCanvas(w, h);
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  return c;
}

async function toBlob(c: OffscreenCanvas | HTMLCanvasElement, type: string, quality: number): Promise<Blob | null> {
  if ("convertToBlob" in c) return c.convertToBlob({ type, quality }).catch(() => null);
  return new Promise((r) => (c as HTMLCanvasElement).toBlob(r, type, quality));
}

/**
 * Downscales to ≤2048px, re-encodes as WebP (smaller sync payloads) and computes a
 * ThumbHash placeholder. Falls back to the original bytes for formats the WebView
 * can't decode (e.g. HEIC on some devices).
 */
export async function storeImage(file: Blob): Promise<StoredImage> {
  let bitmap: ImageBitmap | null = null;
  try {
    bitmap = await createImageBitmap(file, { imageOrientation: "from-image" } as ImageBitmapOptions);
  } catch {
    bitmap = null;
  }
  if (!bitmap) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const hash = new TextDecoder().decode(await core.bin("blob.put", { mime: file.type || "application/octet-stream" }, bytes));
    return { hash, w: 0, h: 0, th: "" };
  }
  const scale = Math.min(1, MAX_EDGE / Math.max(bitmap.width, bitmap.height));
  const w = Math.max(1, Math.round(bitmap.width * scale));
  const h = Math.max(1, Math.round(bitmap.height * scale));
  const c = canvas(w, h);
  const ctx = c.getContext("2d") as CanvasRenderingContext2D;
  ctx.drawImage(bitmap, 0, 0, w, h);

  // ThumbHash wants ≤100px.
  const ts = Math.min(1, 100 / Math.max(w, h));
  const tw = Math.max(1, Math.round(w * ts));
  const tch = Math.max(1, Math.round(h * ts));
  const tc = canvas(tw, tch);
  const tctx = tc.getContext("2d") as CanvasRenderingContext2D;
  tctx.drawImage(bitmap, 0, 0, tw, tch);
  const th = b64(rgbaToThumbHash(tw, tch, tctx.getImageData(0, 0, tw, tch).data));
  bitmap.close();

  let blob = await toBlob(c, "image/webp", 0.82);
  let mime = "image/webp";
  if (!blob || blob.type !== "image/webp") {
    blob = await toBlob(c, "image/jpeg", 0.85);
    mime = "image/jpeg";
  }
  // Keep the original if re-encoding didn't help (already-small PNG/GIF etc).
  let bytes: Uint8Array;
  if (blob && (blob.size < file.size || scale < 1)) bytes = new Uint8Array(await blob.arrayBuffer());
  else {
    bytes = new Uint8Array(await file.arrayBuffer());
    mime = file.type || mime;
  }
  const hash = new TextDecoder().decode(await core.bin("blob.put", { mime }, bytes));
  return { hash, w, h, th };
}

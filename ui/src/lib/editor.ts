import { Editor, Extension, Node, mergeAttributes } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import TaskList from "@tiptap/extension-task-list";
import TaskItem from "@tiptap/extension-task-item";
import Placeholder from "@tiptap/extension-placeholder";
import { TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { LoroDoc } from "loro-crdt";
import { LoroSyncPlugin, LoroUndoPlugin, undo, redo } from "loro-prosemirror";
import { core } from "./core";
import { storeImage, thumbUrl } from "./images";

// ---------------------------------------------------------------- doc session

/**
 * The editor's live copy of one entry. Local edits are exported as Loro deltas and
 * pushed to the core (debounced); remote changes are pulled with our version vector.
 */
export class DocSession {
  doc = new LoroDoc();
  private lastPushed: ReturnType<LoroDoc["oplogVersion"]> | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private unsub: (() => void) | null = null;
  private pushing: Promise<void> = Promise.resolve();
  onSaved: ((pending: boolean) => void) | null = null;
  view: EditorView | null = null;

  constructor(public id: string) {}

  async load() {
    const snap = await core.bin("doc.load", { id: this.id });
    this.doc.import(snap);
    this.lastPushed = this.doc.oplogVersion();
    this.unsub = this.doc.subscribeLocalUpdates(() => this.schedule());
  }

  private schedule() {
    this.onSaved?.(true);
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => this.flush(), 350);
  }

  flush(): Promise<void> {
    if (this.timer) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    this.pushing = this.pushing.then(async () => {
      const from = this.lastPushed!;
      const now = this.doc.oplogVersion();
      if (from.compare(now) === 0) return;
      const bytes = this.doc.export({ mode: "update", from });
      try {
        await core.bin("doc.push", { id: this.id }, bytes);
        this.lastPushed = now;
        this.onSaved?.(false);
      } catch (e) {
        console.error("push failed", e);
        setTimeout(() => this.schedule(), 2000);
      }
    });
    return this.pushing;
  }

  /** Pull changes the core has that we don't (sync, import append, restore…). */
  async pull() {
    const bytes = await core.bin("doc.since", { id: this.id }, this.doc.oplogVersion().encode());
    if (!bytes.length) return;
    const view = this.view;
    const before = view?.state;
    this.doc.import(bytes);
    if (!view || !before) return;
    // loro-prosemirror rebuilds the caret from offsets measured against the already-updated doc,
    // so text arriving before the caret leaves it behind. Once its own fix-up (a timeout scheduled
    // from the Loro event) has run, map the old selection across the changed range instead.
    await new Promise((r) => setTimeout(r, 0));
    await new Promise((r) => setTimeout(r, 0));
    if (view.isDestroyed) return;
    const a = before.doc.content;
    const b = view.state.doc.content;
    const start = a.findDiffStart(b);
    if (start == null) return;
    let { a: endA, b: endB } = a.findDiffEnd(b)!;
    const overlap = start - Math.min(endA, endB);
    if (overlap > 0) (endA += overlap), (endB += overlap);
    const size = view.state.doc.content.size;
    const map = (p: number) => Math.min(size, p <= start ? p : p >= endA ? p + endB - endA : endB);
    const { anchor, head } = before.selection;
    const doc = view.state.doc;
    view.dispatch(
      view.state.tr
        .setSelection(TextSelection.between(doc.resolve(map(anchor)), doc.resolve(map(head))))
        .setMeta("addToHistory", false),
    );
  }

  async close() {
    await this.flush();
    this.unsub?.();
    core.call("doc.close", { id: this.id }).catch(() => {});
  }
}

// ---------------------------------------------------------------- image node

const imageWaiters = new Set<() => void>();
export function notifyBlobReady() {
  for (const w of imageWaiters) w();
}

export const Photo = Node.create({
  name: "image",
  group: "block",
  atom: true,
  draggable: true,
  selectable: true,
  addAttributes() {
    return {
      hash: { default: null },
      w: { default: null },
      h: { default: null },
      th: { default: null },
    };
  },
  parseHTML() {
    return [{ tag: "figure[data-hash]", getAttrs: (el) => ({ hash: (el as HTMLElement).dataset.hash }) }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["figure", mergeAttributes({ class: "photo", "data-hash": HTMLAttributes.hash })];
  },
  addNodeView() {
    return ({ node }) => {
      const fig = document.createElement("figure");
      fig.className = "photo";
      const img = document.createElement("img");
      img.alt = "";
      img.decoding = "async";
      img.draggable = false;
      const { hash, w, h, th } = node.attrs;
      if (w && h) {
        fig.style.aspectRatio = `${w} / ${h}`;
        fig.style.width = `min(100%, ${w}px)`;
      } else fig.style.minHeight = "120px";
      const ph = thumbUrl(th);
      if (ph) fig.style.backgroundImage = `url("${ph}")`;
      const retry = () => {
        img.src = core.blobUrl(hash) + `?r=${Date.now()}`;
      };
      img.onload = () => {
        img.classList.add("loaded");
        fig.style.minHeight = "";
        imageWaiters.delete(retry);
      };
      img.onerror = () => imageWaiters.add(retry);
      img.src = core.blobUrl(hash);
      fig.appendChild(img);
      return { dom: fig, destroy: () => imageWaiters.delete(retry) };
    };
  },
});

// ---------------------------------------------------------------- editor

const LoroBinding = (doc: LoroDoc) =>
  Extension.create({
    name: "loro",
    addProseMirrorPlugins() {
      return [LoroSyncPlugin({ doc: doc as any }), LoroUndoPlugin({ doc })];
    },
    addKeyboardShortcuts() {
      return {
        "Mod-z": () => undo(this.editor.state, this.editor.view.dispatch),
        "Mod-y": () => redo(this.editor.state, this.editor.view.dispatch),
        "Mod-Shift-z": () => redo(this.editor.state, this.editor.view.dispatch),
      };
    },
  });

export async function insertImages(editor: Editor, files: Iterable<File>) {
  for (const f of files) {
    if (!f.type.startsWith("image/") && !/\.(heic|heif|jpe?g|png|webp|gif|avif)$/i.test(f.name)) continue;
    const img = await storeImage(f);
    editor.chain().focus().insertContent({ type: "image", attrs: img }).run();
  }
}

export function createEditor(el: HTMLElement, session: DocSession, onUpdate: () => void) {
  const editor: Editor = new Editor({
    element: el,
    extensions: [
      StarterKit.configure({
        undoRedo: false,
        heading: { levels: [1, 2, 3] },
        link: { openOnClick: false, autolink: true },
      }),
      TaskList,
      TaskItem.configure({ nested: true }),
      Placeholder.configure({ placeholder: "写点什么吧……" }),
      Photo,
      LoroBinding(session.doc),
    ],
    editorProps: {
      attributes: { class: "prose", spellcheck: "false" },
      handlePaste(_view, event) {
        const files = [...(event.clipboardData?.files ?? [])].filter((f) => f.type.startsWith("image/"));
        if (!files.length) return false;
        insertImages(editor, files);
        return true;
      },
      handleDrop(_view, event) {
        const files = [...((event as DragEvent).dataTransfer?.files ?? [])].filter((f) => f.type.startsWith("image/"));
        if (!files.length) return false;
        event.preventDefault();
        insertImages(editor, files);
        return true;
      },
    },
    onTransaction: onUpdate,
  });
  session.view = editor.view;
  return editor;
}

export { undo, redo };

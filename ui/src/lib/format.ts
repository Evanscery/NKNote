const WEEK = ["日", "一", "二", "三", "四", "五", "六"];

export function localDate(d = new Date()) {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

export function parseDate(s: string) {
  const [y, m, d] = s.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export function weekday(s: string) {
  return "周" + WEEK[parseDate(s).getDay()];
}

export function prettyDate(s: string) {
  const d = parseDate(s);
  const today = parseDate(localDate());
  const diff = Math.round((today.getTime() - d.getTime()) / 86400000);
  if (diff === 0) return "今天";
  if (diff === 1) return "昨天";
  if (diff === 2) return "前天";
  const sameYear = d.getFullYear() === today.getFullYear();
  return `${sameYear ? "" : d.getFullYear() + "年"}${d.getMonth() + 1}月${d.getDate()}日`;
}

export function monthKey(s: string) {
  return s.slice(0, 7);
}

export function monthLabel(key: string) {
  const [y, m] = key.split("-").map(Number);
  const now = new Date();
  return y === now.getFullYear() ? `${m}月` : `${y}年${m}月`;
}

export function ago(ms: number | null | undefined) {
  if (!ms) return "从未";
  const s = Math.round((Date.now() - ms) / 1000);
  if (s < 45) return "刚刚";
  if (s < 3600) return `${Math.round(s / 60)} 分钟前`;
  if (s < 86400) return `${Math.round(s / 3600)} 小时前`;
  return `${Math.round(s / 86400)} 天前`;
}

export function bytes(n: number) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

export const MOODS: { key: string; emoji: string; label: string }[] = [
  { key: "happy", emoji: "😄", label: "开心" },
  { key: "calm", emoji: "🙂", label: "平静" },
  { key: "meh", emoji: "😐", label: "一般" },
  { key: "tired", emoji: "😮‍💨", label: "疲惫" },
  { key: "sad", emoji: "😢", label: "难过" },
  { key: "angry", emoji: "😠", label: "生气" },
];

export function moodEmoji(key: string | null | undefined) {
  return MOODS.find((m) => m.key === key)?.emoji ?? "";
}

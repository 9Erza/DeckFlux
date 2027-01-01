import { defaultIcon, isTile } from "./actions.js";
import { t } from "./i18n.svelte.js";
import { ICONS } from "./icons.js";

export const DEFAULT_COLOR = "#000000";

/** Draws a screen as a PNG data URL, or returns undefined for an empty one. */
export async function renderImage(binding, [width, height]) {
  const { color, action } = binding;
  // A statistic is just a number, so it says which one unless the user typed a label.
  const source = action?.id === "monitor" ? action.params.source : undefined;
  // Likewise the weather says where, and an address what it is.
  const about =
    source ? t(`short.${source}`)
    : action?.id === "weather" ? action.params.city
    : action?.id === "status" ? action.params.url.replace(/^https?:\/\/(www\.)?/, "").split("/")[0]
    // The tape alone does not say what the key does.
    : action?.id === "obs" && action.params.command === "save_replay" ? t("command.obs.save_replay")
    : undefined;
  const label = binding.label ?? (about || undefined);
  const style = binding.style ?? {};
  // A live tile's value takes the middle, so it gets no icon unless chosen.
  const icon = binding.icon ?? (isTile(action) ? undefined : defaultIcon(action));
  if (!icon && !label && !color) return undefined;

  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  const g = canvas.getContext("2d");
  // The background is a rounded tile. The screens cannot show transparency, so
  // the corners around it are black, like the deck itself.
  g.fillStyle = DEFAULT_COLOR;
  g.fillRect(0, 0, width, height);
  g.beginPath();
  g.roundRect(0, 0, width, height, Math.min(width, height) * 0.2);
  g.fillStyle = color ?? DEFAULT_COLOR;
  g.fill();
  g.clip();

  // The screens are small: keep a margin, and give a lone label or icon more room.
  const margin = width * 0.08;
  const room = width - 2 * margin;
  // The lower edge of a key cap hides the bottom of its screen.
  const foot = height * 0.14;
  const position = style.position ?? (icon || isTile(action) ? "bottom" : "middle");
  const scaleText = { small: 0.8, large: 1.3 }[style.size] ?? 1;
  // Under a live value the caption stays small and on one line.
  const caption = !icon && isTile(action);
  let font = Math.round(height * (caption ? 0.15 : icon === "lucide:replay" ? 0.14 : icon ? 0.17 : 0.24) * scaleText);
  const family = { heavy: "Impact", mono: "Consolas, Menlo", serif: "Times New Roman" }[style.font] ?? "system-ui";
  const setFont = () => (g.font = `600 ${font}px ${family}, sans-serif`);
  setFont();
  const split = () => (caption && !label.includes("\n") ? [label] : wrap(g, label, room));
  let lines = label ? split() : [];
  while (font > height * 0.11 && lines.some((line) => g.measureText(line).width > room)) {
    font--;
    setFont();
    lines = split();
  }
  const textHeight = lines.length * font * 1.15;

  if (icon) {
    const builtIn = icon.startsWith("lucide:");
    const image = await load(builtIn ? iconUrl(icon.slice(7), style.icon_color) : icon);
    if (!builtIn && style.fill) {
      // Cover the whole screen; the label is drawn on top.
      const scale = Math.max(width / image.width, height / image.height);
      const w = image.width * scale;
      const h = image.height * scale;
      g.drawImage(image, (width - w) / 2, (height - h) / 2, w, h);
    } else {
      const space = lines.length && position !== "middle" ? height - textHeight - (position === "bottom" ? foot : margin) : height;
      // Our own full-colour drawings may be bigger than a line icon.
      const fraction = icon === "lucide:cup" ? 0.8 : icon === "lucide:replay" ? 0.95 : builtIn ? 0.62 : 0.86;
      const box = Math.min(width, space) * fraction;
      const scale = box / Math.max(image.width, image.height);
      const w = image.width * scale;
      const h = image.height * scale;
      const offset = position === "top" ? height - space : 0;
      const pad = position === "bottom" && lines.length ? margin / 2 : 0;
      g.drawImage(image, (width - w) / 2, offset + pad + (space - h) / 2, w, h);
    }
  }
  if (lines.length) {
    g.textAlign = "center";
    g.textBaseline = "middle";
    const top = {
      top: margin,
      middle: (height - textHeight) / 2,
      bottom: height - foot - textHeight,
    }[position];
    // An outline keeps the text readable on top of a picture.
    g.lineWidth = font / 6;
    g.lineJoin = "round";
    g.strokeStyle = "#000a";
    g.fillStyle = style.text_color ?? "#ffffff";
    lines.forEach((line, i) => {
      const y = top + font * 1.15 * (i + 0.5);
      if (style.fill || position === "middle") g.strokeText(line, width / 2, y, room);
      g.fillText(line, width / 2, y, room);
    });
  }
  return canvas.toDataURL("image/png");
}

/** Splits a label into at most two lines, at a typed line break or between words. */
function wrap(g, label, room) {
  if (label.includes("\n")) return label.split("\n").slice(0, 2);
  const words = label.split(" ");
  if (words.length < 2 || g.measureText(label).width <= room) return [label];
  const splits = words.slice(1).map((_, i) => [
    words.slice(0, i + 1).join(" "),
    words.slice(i + 1).join(" "),
  ]);
  const width = (lines) => Math.max(...lines.map((line) => g.measureText(line).width));
  return splits.reduce((best, next) => (width(next) < width(best) ? next : best));
}

/** A built-in icon as a white image of a generous size. */
function iconUrl(name, color = "#ffffff") {
  const svg = (ICONS[name] ?? ICONS.ban)
    .replace('width="24"', 'width="256"')
    .replace('height="24"', 'height="256"')
    .replace("currentColor", color);
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** Reads a picked file and shrinks it, so the configuration stays small. */
export async function readIcon(file) {
  // A data URL is needed: the content security policy does not allow blob images.
  const data = await new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
  return shrinkIcon(data);
}

export async function shrinkIcon(data) {
  const image = await load(data);
  // A drawing has no size of its own to keep, so it is drawn large.
  const most = data.startsWith("data:image/svg") ? Infinity : 1;
  const scale = Math.min(most, 176 / Math.max(image.width, image.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(image.width * scale));
  canvas.height = Math.max(1, Math.round(image.height * scale));
  canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/png");
}

function load(src) {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error(t("error.image")));
    image.src = src;
  });
}

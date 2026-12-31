import { defaultIcon } from "./actions.js";
import { ICONS } from "./icons.js";

export const DEFAULT_COLOR = "#000000";

/** Draws a screen as a PNG data URL, or returns undefined for an empty one. */
export async function renderImage(binding, [width, height]) {
  const { label, color, action } = binding;
  const icon = binding.icon ?? defaultIcon(action);
  if (!icon && !label && !color) return undefined;

  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  const g = canvas.getContext("2d");
  g.fillStyle = color ?? DEFAULT_COLOR;
  g.fillRect(0, 0, width, height);

  // The screens are small: keep a margin, and give a lone label or icon more room.
  const margin = width * 0.08;
  let font = Math.round(height * (icon ? 0.17 : 0.24));
  g.font = `600 ${font}px system-ui, sans-serif`;
  while (label && font > height * 0.12 && g.measureText(label).width > width - 2 * margin) {
    g.font = `600 ${--font}px system-ui, sans-serif`;
  }

  if (icon) {
    const builtIn = icon.startsWith("lucide:");
    const image = await load(builtIn ? iconUrl(icon.slice(7)) : icon);
    const room = label ? height - font * 1.5 - margin : height;
    const box = Math.min(width, room) * (builtIn ? 0.62 : 0.86);
    const scale = box / Math.max(image.width, image.height);
    const w = image.width * scale;
    const h = image.height * scale;
    g.drawImage(image, (width - w) / 2, (label ? margin : 0) + (room - h) / 2, w, h);
  }
  if (label) {
    g.fillStyle = "#fff";
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.fillText(label, width / 2, icon ? height - margin - font / 2 : height / 2, width - 2 * margin);
  }
  return canvas.toDataURL("image/png");
}

/** A built-in icon as a white image of a generous size. */
function iconUrl(name) {
  const svg = (ICONS[name] ?? ICONS.ban)
    .replace('width="24"', 'width="256"')
    .replace('height="24"', 'height="256"')
    .replace("currentColor", "#fff");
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
  const image = await load(data);
  const scale = Math.min(1, 176 / Math.max(image.width, image.height));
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
    image.onerror = () => reject(new Error("This file is not an image the app can read."));
    image.src = src;
  });
}

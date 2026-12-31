/** Draws a screen image (icon and label on black) and returns it as a PNG data URL. */
export async function renderImage(icon, label, [width, height]) {
  if (!icon && !label) return undefined;
  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  const g = canvas.getContext("2d");
  g.fillStyle = "#000";
  g.fillRect(0, 0, width, height);
  // A label on its own gets more room, the screens are small.
  const font = Math.round(height * (icon ? 0.18 : 0.26));
  if (icon) {
    const image = await load(icon);
    const room = label ? height - font * 1.6 : height;
    const scale = Math.min(width / image.width, room / image.height);
    const w = image.width * scale;
    const h = image.height * scale;
    g.drawImage(image, (width - w) / 2, (room - h) / 2, w, h);
  }
  if (label) {
    g.fillStyle = "#fff";
    g.font = `600 ${font}px system-ui, sans-serif`;
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.fillText(label, width / 2, icon ? height - font : height / 2, width - 6);
  }
  return canvas.toDataURL("image/png");
}

/** Reads a picked file and shrinks it, so the configuration stays small. */
export async function readIcon(file) {
  const url = URL.createObjectURL(file);
  try {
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
  } finally {
    URL.revokeObjectURL(url);
  }
}

function load(src) {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("This file is not an image the app can read."));
    image.src = src;
  });
}

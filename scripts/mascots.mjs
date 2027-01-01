// Draws DeckFlux's own AI tool mascots into app/src-tauri/mascots.
// Run on Windows with Edge: node scripts/mascots.mjs
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const SIZE = 160;
const out = resolve(import.meta.dirname, "../app/src-tauri/mascots");
const edge = join(process.env["ProgramFiles(x86)"], "Microsoft/Edge/Application/msedge.exe");

const line = (d, color, width = 7) =>
  `<path d="${d}" fill="none" stroke="${color}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round"/>`;

// Eyes and mouth of a state, around (100, y).
function face(state, y, ink, glint = "#fff") {
  const eyes = [72, 128];
  const dot = (x, r, ry = r) =>
    `<ellipse cx="${x}" cy="${y}" rx="${r}" ry="${ry}" fill="${ink}"/><circle cx="${x + r / 3}" cy="${y - ry / 3}" r="${r / 3}" fill="${glint}"/>`;
  const smile = line(`M90 ${y + 20} q10 10 20 0`, ink, 5);
  switch (state) {
    case "nodata":
      return eyes.map((x) => line(`M${x - 11} ${y} q11 9 22 0`, ink, 6)).join("") +
        `<circle cx="100" cy="${y + 22}" r="5" fill="${ink}"/>`;
    case "working":
      return eyes.map((x) => dot(x, 10, 8)).join("") +
        line(`M60 ${y - 20} l22 7`, ink, 6) + line(`M140 ${y - 20} l-22 7`, ink, 6) +
        line(`M92 ${y + 23} h16`, ink, 5);
    case "waiting":
      return eyes.map((x) => dot(x, 15)).join("") +
        `<ellipse cx="100" cy="${y + 24}" rx="8" ry="10" fill="${ink}"/>`;
    case "done":
      return eyes.map((x) => line(`M${x - 12} ${y + 4} q12 -17 24 0`, ink, 7)).join("") +
        `<path d="M86 ${y + 16} q14 22 28 0 z" fill="${ink}"/>`;
    default:
      return eyes.map((x) => dot(x, 11)).join("") + smile;
  }
}

// What floats beside the head in a state.
function extra(state) {
  const star = (x, y, r, color) =>
    `<path d="M${x} ${y - r} Q${x} ${y} ${x + r} ${y} Q${x} ${y} ${x} ${y + r} Q${x} ${y} ${x - r} ${y} Q${x} ${y} ${x} ${y - r}z" fill="${color}"/>`;
  switch (state) {
    case "nodata":
      return line("M150 30 h18 l-18 18 h18", "#b9c2d6", 6) + line("M176 10 h12 l-12 12 h12", "#b9c2d6", 4);
    case "working":
      return [148, 165, 182].map((x, i) => `<circle cx="${x}" cy="${34 - i * 9}" r="${5 + i}" fill="#7dd3fc"/>`).join("");
    case "waiting":
      return `<circle cx="168" cy="36" r="28" fill="#fbbf24"/><rect x="163" y="17" width="10" height="24" rx="5" fill="#3b2a05"/><circle cx="168" cy="51" r="6" fill="#3b2a05"/>`;
    case "done":
      return star(170, 34, 20, "#fde047") + star(30, 40, 13, "#fde047") + star(182, 76, 9, "#86efac");
    default:
      return "";
  }
}

const mascots = {
  fox: (state) => `
    <path d="M34 92 L28 22 Q30 12 40 18 L90 58z" fill="#e8743b"/>
    <path d="M166 92 L172 22 Q170 12 160 18 L110 58z" fill="#e8743b"/>
    <path d="M42 66 L39 34 L68 57z" fill="#5b2b1e"/><path d="M158 66 L161 34 L132 57z" fill="#5b2b1e"/>
    <path d="M100 44 C152 44 180 84 178 116 C176 130 190 134 186 138 C168 172 134 188 100 188 C66 188 32 172 14 138 C10 134 24 130 22 116 C20 84 48 44 100 44z" fill="#f28a45"/>
    <path d="M22 128 C44 118 70 128 84 146 Q100 138 116 146 C130 128 156 118 178 128 C166 170 132 188 100 188 C68 188 34 170 22 128z" fill="#fff4e6"/>
    <ellipse cx="100" cy="143" rx="10" ry="7" fill="#43251c"/>
    ${face(state, 108, "#43251c")}
    <circle cx="46" cy="136" r="10" fill="#ff9d8a" opacity=".7"/><circle cx="154" cy="136" r="10" fill="#ff9d8a" opacity=".7"/>`,
  robot: (state) => `
    <rect x="95" y="24" width="10" height="34" fill="#9fb8b4"/>
    <circle cx="100" cy="22" r="15" fill="${state === "working" ? "#7dd3fc" : state === "waiting" ? "#fbbf24" : "#5eead4"}"/>
    <rect x="8" y="98" width="24" height="46" rx="12" fill="#2dbfa6"/><rect x="168" y="98" width="24" height="46" rx="12" fill="#2dbfa6"/>
    <rect x="22" y="52" width="156" height="136" rx="52" fill="#a7f3e0"/>
    <rect x="40" y="76" width="120" height="86" rx="32" fill="#123238"/>
    ${face(state, 108, "#7ff7de", "#fff")}
    <circle cx="70" cy="175" r="5" fill="#2dbfa6"/><circle cx="100" cy="175" r="5" fill="#2dbfa6"/><circle cx="130" cy="175" r="5" fill="#2dbfa6"/>`,
  jelly: (state) => `
    ${[52, 84, 116, 148].map((x, i) => line(`M${x} 138 q${i % 2 ? 14 : -14} 14 0 26 q${i % 2 ? -12 : 12} 11 0 22`, "#8b9cf7", 13)).join("")}
    <path d="M100 34 C152 34 180 76 180 122 C180 140 168 148 156 142 C146 152 132 152 120 143 C108 153 92 153 80 143 C68 152 54 152 44 142 C32 148 20 140 20 122 C20 76 48 34 100 34z" fill="#b3bdff"/>
    <ellipse cx="62" cy="70" rx="17" ry="10" transform="rotate(-35 62 70)" fill="#fff" opacity=".65"/>
    ${face(state, 100, "#27235c")}
    <circle cx="48" cy="124" r="9" fill="#f7a8d8" opacity=".8"/><circle cx="152" cy="124" r="9" fill="#f7a8d8" opacity=".8"/>`,
};

const work = mkdtempSync(join(tmpdir(), "mascots-"));
for (const [name, draw] of Object.entries(mascots)) {
  for (const state of ["nodata", "idle", "working", "waiting", "done"]) {
    const page = join(work, `${name}-${state}.svg`);
    writeFileSync(
      page,
      `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 200 200">${draw(state)}${extra(state)}</svg>`,
    );
    const png = join(out, `${name}-${state}.png`);
    execFileSync(edge, [
      "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
      `--user-data-dir=${join(work, "profile")}`, "--default-background-color=00000000",
      `--window-size=${SIZE},${SIZE}`, `--screenshot=${png}`, pathToFileURL(page).href,
    ], { stdio: "ignore" });
    statSync(png);
  }
}
try { rmSync(work, { recursive: true, force: true }); } catch {}
console.log("done");

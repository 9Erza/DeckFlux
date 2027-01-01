<script>
  import Icon from "./Icon.svelte";
  import { controlName, defaultIcon, isTile, sample, summary } from "./actions.js";
  import { t } from "./i18n.svelte.js";
  import { ASSIGN } from "./actions.js";

  let { layout, name, controls, profiles, selected, pressed, values, onselect, onmove, onassign, onmenu } = $props();

  const range = (n) => Array.from({ length: n }, (_, i) => i);
  let over = $state("");

  /** A knob with a dial on any of its three controls is one unit. */
  function dialControl(i) {
    return [`knob-press:${i}`, `knob-left:${i}`, `knob-right:${i}`].find(
      (c) => controls[c]?.action?.id === "dial",
    );
  }

  function describe(control) {
    const b = controls[control];
    return b?.label || summary(b?.action, profiles) || t("deck.empty");
  }

  /** Keys, strip zones and knob actions can be dragged onto each other. */
  function drag(control) {
    return {
      draggable: !!controls[control],
      oncontextmenu: (e) => {
        e.preventDefault();
        onmenu(control, e);
      },
      ondragstart: (e) => e.dataTransfer.setData("text/plain", control),
      ondragover: (e) => {
        e.preventDefault();
        over = control;
      },
      ondragleave: () => (over = ""),
      ondrop: (e) => {
        e.preventDefault();
        over = "";
        const ready = e.dataTransfer.getData(ASSIGN);
        if (ready) onassign(control, JSON.parse(ready));
        else onmove(e.dataTransfer.getData("text/plain"), control);
      },
    };
  }
  // The whole deck stays in view: a short window shrinks it instead of cutting off the knobs.
  function fit(node) {
    const main = node.closest("main");
    if (!main) return;
    const run = () => {
      node.style.zoom = 1;
      const room = main.getBoundingClientRect().bottom - node.getBoundingClientRect().top - main.scrollTop - 24;
      node.style.zoom = Math.max(0.6, Math.min(1, room / node.offsetHeight));
    };
    const watch = new ResizeObserver(run);
    watch.observe(main);
    watch.observe(node.querySelector(".knobs") ?? node.firstElementChild);
    return { destroy: () => watch.disconnect() };
  }
</script>

{#snippet screen(control, kind)}
  {@const b = controls[control]}
  <button
    class="screen {kind}"
    class:selected={selected === control}
    class:pressed={pressed.includes(control)}
    class:over={over === control}
    aria-pressed={selected === control}
    aria-label="{controlName(control)}: {describe(control)}"
    title={b ? describe(control) : controlName(control)}
    onclick={() => onselect(control)}
    {...drag(control)}
  >
    <!-- While a deck shows it, the picture is the very one the deck has. -->
    {#if values[control]}
      <img src={values[control]} alt="" draggable="false" />
    {:else if b?.image}
      <img src={b.image} alt="" draggable="false" />
    {/if}
    {#if isTile(b?.action) && !values[control]}
      <span class="value" style:color={b.style?.text_color}>{sample(b.action)}</span>
    {:else if !b?.image && !values[control]}
      <span class="plus">+</span>
    {/if}
  </button>
{/snippet}

{#snippet chip(control, mark)}
  {@const action = controls[control]?.action}
  <button
    class="chip"
    class:empty={!action}
    class:selected={selected === control}
    class:pressed={pressed.includes(control)}
    class:over={over === control}
    aria-pressed={selected === control}
    aria-label="{controlName(control)}: {describe(control)}"
    onclick={() => onselect(control)}
    {...drag(control)}
  >
    <span class="mark">{mark}</span>
    {#if action}
      <Icon name={defaultIcon(action)?.slice(7)} size={14} />
    {/if}
    <span class="name">{action ? describe(control) : "+"}</span>
  </button>
{/snippet}

<div class="body" use:fit style:--keys={layout.key_columns} style:--knobs={layout.knobs || 1}>
  {#if name}
    <div class="brand">{name}</div>
  {/if}
  <div class="face">
    <div class="keys">
      {#each range(layout.keys) as i (i)}
        {@render screen(`key:${i}`, "key")}
      {/each}
    </div>
    {#if layout.side}
      <div class="side">
        {#each range(layout.side) as i (i)}
          {@render screen(`side:${i}`, "beside")}
        {/each}
      </div>
    {/if}
  </div>

  {#if layout.strip}
    <div class="strip">
      {#each range(layout.knobs) as i (i)}
        {@render screen(`strip-tap:${i}`, "zone")}
      {/each}
    </div>
    <div class="swipes">
      {@render chip("swipe-left", t("deck.swipeLeft"))}
      {@render chip("swipe-right", t("deck.swipeRight"))}
    </div>
  {/if}

  {#if layout.knobs}
    <div class="knobs">
      {#each range(layout.knobs) as i (i)}
        {@const dial = dialControl(i)}
        <div class="knob">
          <button
            class="dial"
            class:selected={dial ? selected === dial : selected.startsWith("knob-") && selected.endsWith(`:${i}`)}
            class:pressed={["left", "press", "right"].some((k) => pressed.includes(`knob-${k}:${i}`))}
            aria-label={t("deck.knob", { n: i + 1 })}
            onclick={() => onselect(dial ?? `knob-press:${i}`)}
          ></button>
          {#if dial}
            {@render chip(dial, "◉")}
          {:else}
            {@render chip(`knob-left:${i}`, "↺")}
            {@render chip(`knob-press:${i}`, "⤓")}
            {@render chip(`knob-right:${i}`, "↻")}
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .body {
    width: min(100%, 640px);
    box-sizing: border-box;
    padding: 1.1rem 1.35rem 1.35rem;
    border-radius: 26px;
    background: linear-gradient(165deg, #313847, #1d222d 45%, #171b24);
    border: 1px solid #3b4354;
    box-shadow:
      inset 0 1px 0 #ffffff1f,
      0 2px 4px #0006,
      0 30px 70px #0009;
    display: flex;
    flex-direction: column;
    gap: 0.9rem;
  }
  .brand {
    text-align: center;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.24em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .face {
    display: flex;
    align-items: stretch;
    gap: 0.9rem;
  }
  .keys,
  .strip,
  .knobs,
  .swipes {
    display: grid;
    gap: 0.9rem;
  }
  .keys {
    flex: 1;
    grid-template-columns: repeat(var(--keys), minmax(0, 1fr));
  }
  .side {
    width: 11%;
    display: grid;
    grid-auto-rows: 1fr;
    gap: 2px;
    padding: 4px;
    background: #000;
    border-radius: 10px;
    box-shadow: inset 0 0 0 1px #ffffff14;
  }
  .strip {
    grid-template-columns: repeat(var(--knobs), minmax(0, 1fr));
    gap: 2px;
    background: #000;
    border-radius: 12px;
    padding: 6px;
    box-shadow: inset 0 0 0 1px #ffffff14;
  }
  .swipes {
    grid-template-columns: 1fr 1fr;
    margin-top: -0.5rem;
  }
  .knobs {
    grid-template-columns: repeat(var(--knobs), minmax(0, 1fr));
  }
  .screen {
    padding: 0;
    background: #000;
    overflow: hidden;
    display: grid;
    place-items: center;
    transition:
      transform 0.12s ease,
      box-shadow 0.12s ease,
      border-color 0.12s ease;
  }
  .key {
    aspect-ratio: 1;
    border-radius: 14px;
    border: 1px solid #0a0c10;
    box-shadow:
      0 0 0 1px #ffffff17,
      0 4px 8px #0007;
  }
  .key:hover {
    transform: translateY(-2px);
    box-shadow:
      0 0 0 1px #ffffff45,
      0 8px 16px #0008;
  }
  .key:active {
    transform: translateY(0);
  }
  .zone {
    aspect-ratio: 176 / 112;
    border-radius: 6px;
    border-color: transparent;
  }
  .beside {
    min-height: 0;
    border-radius: 6px;
    border-color: transparent;
  }
  .screen > * {
    grid-area: 1 / 1;
    min-width: 0;
    min-height: 0;
  }
  .screen img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .value {
    z-index: 1;
    font-weight: 700;
    font-size: 1.2rem;
    color: #fff;
  }
  .beside .value {
    font-size: 0.8rem;
  }
  .plus {
    color: var(--muted);
    font-size: 1.4rem;
    opacity: 0.25;
    transition: opacity 0.12s ease;
  }
  .screen:hover .plus {
    opacity: 1;
  }
  .knob {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    min-width: 0;
  }
  .dial {
    align-self: center;
    width: 54px;
    height: 54px;
    border-radius: 50%;
    margin-bottom: 0.35rem;
    border: 2px solid #07090d;
    background:
      radial-gradient(circle at 50% 50%, #2b313d 0 52%, transparent 54%),
      conic-gradient(#565e70, #1b1f28, #474e5e, #1b1f28, #565e70);
    box-shadow:
      0 0 0 1px #ffffff17,
      0 6px 12px #0009;
  }
  .dial:hover {
    filter: brightness(1.15);
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0.3rem 0.4rem;
    font-size: 11.5px;
    min-width: 0;
    justify-content: flex-start;
    background: #ffffff0a;
    border-color: #ffffff14;
  }
  .chip .mark {
    color: var(--muted);
    white-space: nowrap;
  }
  .chip .name {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    text-align: left;
  }
  .chip.empty {
    background: transparent;
    color: var(--muted);
  }
  .screen.selected,
  .chip.selected,
  .dial.selected {
    border-color: var(--accent);
  }
  .key.selected,
  .beside.selected,
  .zone.selected,
  .dial.selected {
    box-shadow:
      0 0 0 2px var(--accent),
      0 0 18px #4cc2ff55;
  }
  .screen.pressed,
  .chip.pressed,
  .dial.pressed {
    border-color: #4ade80;
    box-shadow:
      0 0 0 2px #4ade80,
      0 0 20px #4ade8077;
  }
  .key.pressed {
    transform: scale(0.95);
  }
  .over {
    outline: 2px dashed var(--accent);
    outline-offset: 2px;
  }
</style>

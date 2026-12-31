<script>
  import Icon from "./Icon.svelte";
  import { controlName, defaultIcon, isTile, sample, summary } from "./actions.js";
  import { t } from "./i18n.svelte.js";

  let { layout, controls, profiles, selected, onselect, onmove, onmenu } = $props();

  const range = (n) => Array.from({ length: n }, (_, i) => i);
  let over = $state("");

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
        onmove(e.dataTransfer.getData("text/plain"), control);
      },
    };
  }
</script>

{#snippet screen(control, kind)}
  {@const b = controls[control]}
  <button
    class="screen {kind}"
    class:selected={selected === control}
    class:over={over === control}
    aria-pressed={selected === control}
    aria-label="{controlName(control)}: {describe(control)}"
    title={b ? describe(control) : controlName(control)}
    onclick={() => onselect(control)}
    {...drag(control)}
  >
    {#if b?.image}
      <img src={b.image} alt="" draggable="false" />
    {/if}
    {#if isTile(b?.action)}
      <span class="value" style:color={b.style?.text_color}>{sample(b.action)}</span>
    {:else if !b?.image}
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
    <span class="name">{action ? describe(control) : t("deck.add")}</span>
  </button>
{/snippet}

<div class="body" style:--keys={layout.key_columns} style:--knobs={layout.knobs || 1}>
  <div class="keys">
    {#each range(layout.keys) as i (i)}
      {@render screen(`key:${i}`, "key")}
    {/each}
  </div>

  {#if layout.strip_image}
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
        <div class="knob">
          <button
            class="dial"
            class:selected={selected.startsWith("knob-") && selected.endsWith(`:${i}`)}
            aria-label={t("deck.knob", { n: i + 1 })}
            onclick={() => onselect(`knob-press:${i}`)}
          ></button>
          {@render chip(`knob-left:${i}`, "↺")}
          {@render chip(`knob-press:${i}`, "⤓")}
          {@render chip(`knob-right:${i}`, "↻")}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .body {
    width: min(100%, 580px);
    box-sizing: border-box;
    padding: 1.25rem;
    border-radius: 28px;
    background: linear-gradient(#232833, #1a1e27);
    border: 1px solid var(--line);
    box-shadow: 0 24px 60px #0008;
    display: flex;
    flex-direction: column;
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
    grid-template-columns: repeat(var(--keys), minmax(0, 1fr));
  }
  .strip {
    grid-template-columns: repeat(var(--knobs), minmax(0, 1fr));
    gap: 2px;
    background: #000;
    border-radius: 12px;
    padding: 6px;
  }
  .swipes {
    grid-template-columns: 1fr 1fr;
    margin-top: -0.6rem;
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
  }
  .key {
    aspect-ratio: 1;
    border-radius: 14px;
  }
  .zone {
    aspect-ratio: 176 / 112;
    border-radius: 6px;
    border-color: transparent;
  }
  .screen > * {
    grid-area: 1 / 1;
  }
  .screen img {
    width: 100%;
    height: 100%;
  }
  .value {
    z-index: 1;
    font-weight: 700;
    font-size: 1.2rem;
    color: #fff;
  }
  .plus {
    color: var(--muted);
    font-size: 1.4rem;
    opacity: 0.35;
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
    width: 48px;
    height: 48px;
    border-radius: 50%;
    margin-bottom: 0.3rem;
    background: radial-gradient(circle at 35% 30%, #4a5162, #12151b 70%);
    border: 3px solid #0b0d12;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0.25rem 0.3rem;
    font-size: 11.5px;
    min-width: 0;
    justify-content: flex-start;
  }
  .chip .mark {
    color: var(--muted);
    white-space: nowrap;
  }
  .chip .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip.empty {
    background: transparent;
    border-style: dashed;
    color: var(--muted);
  }
  .screen.selected,
  .chip.selected,
  .dial.selected {
    border-color: var(--accent);
  }
  .over {
    outline: 2px dashed var(--accent);
    outline-offset: 2px;
  }
</style>

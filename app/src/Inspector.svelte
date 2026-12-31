<script>
  import ActionFields from "./ActionFields.svelte";
  import Icon from "./Icon.svelte";
  import { controlName, defaultIcon, summary } from "./actions.js";
  import { ICONS } from "./icons.js";

  let {
    control, binding, profiles, folders, canPaste,
    onupdate, onnewfolder, oncopy, onpaste, onclear, onfile,
  } = $props();

  const COLORS = [
    undefined, "#1d4ed8", "#0f766e", "#15803d", "#a16207", "#c2410c", "#b91c1c", "#be185d",
    "#6d28d9", "#374151",
  ];

  let hasScreen = $derived(control.startsWith("key:") || control.startsWith("strip-tap:"));
  let picking = $state(false);
  let file;

  // The icon list closes when another control is selected.
  $effect(() => {
    control;
    picking = false;
  });

  function chooseIcon(icon) {
    picking = false;
    onupdate({ icon });
  }
</script>

<header>
  <div>
    <h2>{controlName(control)}</h2>
    <p>{summary(binding.action, profiles) || "Nothing assigned"}</p>
  </div>
  <button class="tool" title="Copy (Ctrl+C)" aria-label="Copy" onclick={oncopy}>
    <Icon name="copy" />
  </button>
  <button class="tool" title="Paste (Ctrl+V)" aria-label="Paste" disabled={!canPaste} onclick={onpaste}>
    <Icon name="clipboard" />
  </button>
  <button class="tool" title="Clear (Delete)" aria-label="Clear" onclick={onclear}>
    <Icon name="trash" />
  </button>
</header>

{#if hasScreen}
  <section>
    <h3>Appearance</h3>
    <label>
      Label
      <input
        value={binding.label ?? ""}
        placeholder="Text on the screen"
        onchange={(e) => onupdate({ label: e.target.value })}
      />
    </label>
    <div class="row">
      <button aria-expanded={picking} onclick={() => (picking = !picking)}>Choose icon</button>
      <button onclick={() => file.click()}>Own image…</button>
      {#if binding.icon !== undefined}
        <button onclick={() => chooseIcon(undefined)}>Reset</button>
      {/if}
      <input bind:this={file} type="file" accept="image/*" hidden onchange={onfile} />
    </div>
    {#if picking}
      <div class="icons">
        {#each Object.keys(ICONS) as name (name)}
          <button
            class:on={(binding.icon ?? defaultIcon(binding.action)) === `lucide:${name}`}
            title={name}
            aria-label={name}
            onclick={() => chooseIcon(`lucide:${name}`)}
          >
            <Icon {name} />
          </button>
        {/each}
      </div>
    {/if}
    <div class="swatches" role="group" aria-label="Background colour">
      {#each COLORS as color (color)}
        <button
          class:on={binding.color === color}
          aria-label={color ?? "black"}
          aria-pressed={binding.color === color}
          style:background={color ?? "#000"}
          onclick={() => onupdate({ color })}
        ></button>
      {/each}
    </div>
  </section>
{/if}

<section>
  <h3>Action</h3>
  <ActionFields
    action={binding.action}
    {profiles}
    {folders}
    onchange={(action) => onupdate({ action })}
    {onnewfolder}
  />
</section>

<style>
  header {
    display: flex;
    gap: 0.35rem;
    align-items: flex-start;
  }
  header div {
    flex: 1;
    min-width: 0;
  }
  h2 {
    margin: 0;
    font-size: 17px;
  }
  p {
    margin: 0.15rem 0 0;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  h3 {
    margin: 1.4rem 0 0.6rem;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--muted);
  }
  .tool {
    padding: 0.4rem;
    display: inline-flex;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }
  .icons {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 0.25rem;
    margin-top: 0.6rem;
  }
  .icons button {
    display: grid;
    place-items: center;
    padding: 0.4rem 0;
  }
  .icons .on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .swatches {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    margin-top: 0.75rem;
  }
  .swatches button {
    width: 22px;
    height: 22px;
    padding: 0;
    border-radius: 50%;
  }
  .swatches .on {
    box-shadow: 0 0 0 2px var(--panel), 0 0 0 4px var(--accent);
  }
</style>

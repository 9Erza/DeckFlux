<script>
  import ActionFields from "./ActionFields.svelte";
  import Icon from "./Icon.svelte";
  import { controlName, defaultIcon, summary } from "./actions.js";
  import { t } from "./i18n.svelte.js";
  import { ICONS } from "./icons.js";

  let {
    control, binding, profiles, folders, canPaste,
    onupdate, onnewfolder, oncopy, onpaste, onclear, onfile, onstyleall,
  } = $props();

  const COLORS = [
    undefined, "#1d4ed8", "#0f766e", "#15803d", "#a16207", "#c2410c", "#b91c1c", "#be185d",
    "#6d28d9", "#374151",
  ];

  let hasScreen = $derived(control.startsWith("key:") || control.startsWith("strip-tap:"));
  let picking = $state(false);
  let holding = $state(false);
  let style = $derived(binding.style ?? {});
  let isKey = $derived(control.startsWith("key:"));
  let file;

  // The icon list closes when another control is selected.
  $effect(() => {
    control;
    picking = false;
    holding = false;
  });

  function restyle(patch) {
    const next = { ...style, ...patch };
    for (const [name, value] of Object.entries(next)) if (!value) delete next[name];
    onupdate({ style: Object.keys(next).length ? next : undefined });
  }

  function chooseIcon(icon) {
    picking = false;
    onupdate({ icon });
  }
</script>

<header>
  <div>
    <h2>{controlName(control)}</h2>
    <p>{summary(binding.action, profiles) || t("inspector.nothing")}</p>
  </div>
  <button class="tool" title={t("inspector.copy")} aria-label={t("common.copy")} onclick={oncopy}>
    <Icon name="copy" />
  </button>
  <button class="tool" title={t("inspector.paste")} aria-label={t("common.paste")} disabled={!canPaste} onclick={onpaste}>
    <Icon name="clipboard" />
  </button>
  <button class="tool" title={t("inspector.delete")} aria-label={t("common.delete")} onclick={onclear}>
    <Icon name="trash" />
  </button>
</header>

{#if hasScreen}
  <section>
    <h3>{t("inspector.appearance")}</h3>
    <label>
      {t("inspector.label")}
      <textarea
        rows="2"
        value={binding.label ?? ""}
        placeholder={t("inspector.labelHint")}
        onchange={(e) => onupdate({ label: e.target.value })}></textarea>
    </label>
    <div class="row">
      <button aria-expanded={picking} onclick={() => (picking = !picking)}>
        {t("inspector.chooseIcon")}
      </button>
      <button onclick={() => file.click()}>{t("inspector.ownImage")}</button>
      {#if binding.icon !== undefined}
        <button onclick={() => chooseIcon(undefined)}>{t("inspector.resetIcon")}</button>
      {/if}
      <input bind:this={file} type="file" accept="image/*" hidden onchange={onfile} />
    </div>
    {#if picking}
      <div class="icons">
        {#each Object.keys(ICONS) as name (name)}
          <button
            class:on={(binding.icon ?? defaultIcon(binding.action)) === `lucide:${name}`}
            aria-label={name}
            onclick={() => chooseIcon(`lucide:${name}`)}
          >
            <Icon {name} />
          </button>
        {/each}
      </div>
    {/if}
    <div class="swatches" role="group" aria-label={t("inspector.background")}>
      {#each COLORS as color (color)}
        <button
          class:on={binding.color === color}
          aria-label={color ?? "black"}
          aria-pressed={binding.color === color}
          style:background={color ?? "#000"}
          onclick={() => onupdate({ color })}
        ></button>
      {/each}
      <input
        type="color"
        title={t("inspector.anyColor")}
        aria-label={t("inspector.anyColor")}
        value={binding.color ?? "#000000"}
        onchange={(e) => onupdate({ color: e.target.value })}
      />
    </div>
    <div class="pair">
      <label>
        {t("inspector.textPosition")}
        <select value={style.position ?? ""} onchange={(e) => restyle({ position: e.target.value })}>
          <option value="">{t("inspector.auto")}</option>
          <option value="top">{t("inspector.top")}</option>
          <option value="middle">{t("inspector.middle")}</option>
          <option value="bottom">{t("inspector.bottom")}</option>
        </select>
      </label>
      <label>
        {t("inspector.textSize")}
        <select value={style.size ?? ""} onchange={(e) => restyle({ size: e.target.value })}>
          <option value="small">{t("inspector.small")}</option>
          <option value="">{t("inspector.normal")}</option>
          <option value="large">{t("inspector.large")}</option>
        </select>
      </label>
      <label>
        {t("inspector.textColor")}
        <input
          type="color"
          value={style.text_color ?? "#ffffff"}
          onchange={(e) => restyle({ text_color: e.target.value })}
        />
      </label>
      <label>
        {t("inspector.iconColor")}
        <input
          type="color"
          value={style.icon_color ?? "#ffffff"}
          onchange={(e) => restyle({ icon_color: e.target.value })}
        />
      </label>
    </div>
    {#if binding.icon && !binding.icon.startsWith("lucide:")}
      <label class="check">
        <input type="checkbox" checked={!!style.fill} onchange={(e) => restyle({ fill: e.target.checked })} />
        {t("inspector.fill")}
      </label>
    {/if}
    <div class="row">
      {#if binding.style}
        <button onclick={() => onupdate({ style: undefined })}>{t("inspector.resetStyle")}</button>
      {/if}
      <button onclick={onstyleall} title={t("inspector.styleAllHint")}>
        {t("inspector.styleAll")}
      </button>
    </div>
  </section>
{/if}

<section>
  <h3>{t("inspector.action")}</h3>
  {#if isKey}
    <div class="tabs" role="group" aria-label={t("inspector.when")}>
      <button class:on={!holding} aria-pressed={!holding} onclick={() => (holding = false)}>
        {t("inspector.onPress")}
      </button>
      <button class:on={holding} aria-pressed={holding} onclick={() => (holding = true)}>
        {t("inspector.onHold")}{binding.long_action ? " •" : ""}
      </button>
    </div>
  {/if}
  {#key holding}
    <ActionFields
      action={holding ? binding.long_action : binding.action}
      {profiles}
      {folders}
      onchange={(a) => onupdate(holding ? { long_action: a } : { action: a })}
      onnewfolder={holding ? undefined : onnewfolder}
      onpreset={({ title, icon, action: a }) =>
        onupdate(
          holding
            ? { long_action: a }
            : { action: a, icon, label: binding.label || (hasScreen ? title : undefined) },
        )}
    />
  {/key}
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
  .tabs {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.35rem;
    margin-bottom: 0.6rem;
  }
  .tabs .on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0 0.5rem;
    margin-top: 0.75rem;
  }
  .pair input[type="color"],
  .swatches input {
    width: 100%;
    height: 2.1rem;
    padding: 2px;
  }
  .swatches input {
    width: 2.2rem;
    height: 22px;
  }
  .check {
    flex-direction: row;
    align-items: center;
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

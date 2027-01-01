<script>
  import ActionFields from "./ActionFields.svelte";
  import Icon from "./Icon.svelte";
  import { controlName, defaultIcon, onLook, summary } from "./actions.js";
  import { t } from "./i18n.svelte.js";
  import { ICONS } from "./icons.js";
  import IconSets from "./IconSets.svelte";
  import { shrinkIcon } from "./render.js";

  let {
    control, binding, profiles, folders, canPaste,
    onupdate, onnewfolder, oncopy, onpaste, onclear, onfile, onstyleall, holds,
  } = $props();

  const COLORS = [
    undefined, "#1d4ed8", "#0f766e", "#15803d", "#a16207", "#c2410c", "#b91c1c", "#be185d",
    "#6d28d9", "#374151",
  ];

  let hasScreen = $derived(control.startsWith("key:") || control.startsWith("strip-tap:") || control.startsWith("side:"));
  let picking = $state(false);
  // A screen beside the keys has no button, so only what shows by itself fits it.
  let displayOnly = $derived(control.startsWith("side:"));
  // Which half of the panel is open.
  let page = $state("action");
  let showLook = $derived(hasScreen && page === "look");
  // Which of a key's actions is being edited.
  const SLOTS = { press: "action", hold: "long_action", double: "double_action" };
  let when = $state("press");
  let slot = $derived(SLOTS[when]);
  let style = $derived(binding.style ?? {});
  let isKey = $derived(control.startsWith("key:"));
  let file;
  // The look being edited: the normal one, or the one while the action is on.
  let onTab = $state(false);
  let defaults = $derived(onLook(binding.action));
  let lit = $derived(onTab && !!defaults);
  let look = $derived(lit ? (binding.on ?? {}) : binding);

  // While on, no colour means the default one, so black has to be spelled out.
  let shown = $derived(lit ? (look.color ?? defaults.color) : look.color);
  const swatch = (color) => (lit ? (color ?? "#000000") : color);

  let currentIcon = $derived(
    look.icon ?? (lit ? defaults.icon : undefined) ?? binding.icon ?? defaultIcon(binding.action),
  );

  function change(patch) {
    if (!lit) return onupdate(patch);
    const on = { ...binding.on, ...patch };
    for (const [name, value] of Object.entries(on)) if (!value) delete on[name];
    onupdate({ on: Object.keys(on).length ? on : undefined });
  }

  // The icon list closes when another control is selected.
  $effect(() => {
    control;
    picking = false;
    when = "press";
    onTab = false;
  });

  function restyle(patch) {
    const next = { ...style, ...patch };
    for (const [name, value] of Object.entries(next)) if (!value) delete next[name];
    onupdate({ style: Object.keys(next).length ? next : undefined });
  }

  function chooseIcon(icon) {
    picking = false;
    change({ icon });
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
  <div class="pages" role="group" aria-label={t("app.selectedControl")}>
    {#each [["action", displayOnly ? "inspector.shows" : "inspector.action"], ["look", "inspector.appearance"]] as [id, title] (id)}
      <button class:on={page === id} aria-pressed={page === id} onclick={() => (page = id)}>{t(title)}</button>
    {/each}
  </div>
{/if}

{#if showLook}
  <section>
    {#if defaults}
      <div class="tabs" role="group" aria-label={t("inspector.state")}>
        <button class:on={!lit} aria-pressed={!lit} onclick={() => (onTab = false)}>
          {t("inspector.stateNormal")}
        </button>
        <button class:on={lit} aria-pressed={lit} onclick={() => (onTab = true)}>
          {t("inspector.stateOn")}
        </button>
      </div>
    {/if}
    {#if lit && binding.on_image}
      <img class="preview" src={binding.on_image} alt={t("inspector.stateOn")} />
    {/if}
    <label>
      {t("inspector.label")}
      <textarea
        rows="2"
        value={look.label ?? ""}
        placeholder={t("inspector.labelHint")}
        onchange={(e) => change({ label: e.target.value })}></textarea>
    </label>
    <div class="row">
      <button aria-expanded={picking} onclick={() => (picking = !picking)}>
        {t("inspector.chooseIcon")}
      </button>
      <button onclick={() => file.click()}>{t("inspector.ownImage")}</button>
      {#if look.icon !== undefined}
        <button onclick={() => chooseIcon(undefined)}>{t("inspector.resetIcon")}</button>
      {/if}
      <input bind:this={file} type="file" accept="image/*" hidden onchange={(e) => onfile(e, (icon) => change({ icon }))} />
    </div>
    {#if picking}
      <div class="icons">
        {#each Object.keys(ICONS) as name (name)}
          <button
            class:on={currentIcon === `lucide:${name}`}
            aria-label={name}
            onclick={() => chooseIcon(`lucide:${name}`)}
          >
            <Icon {name} />
          </button>
        {/each}
      </div>
      <IconSets onpick={async (url) => chooseIcon(await shrinkIcon(url))} />
    {/if}
    <div class="swatches" role="group" aria-label={t("inspector.background")}>
      {#each COLORS as color (color)}
        <button
          class:on={shown === swatch(color)}
          aria-label={color ?? "black"}
          aria-pressed={shown === swatch(color)}
          style:background={color ?? "#000"}
          onclick={() => change({ color: swatch(color) })}
        ></button>
      {/each}
      <input
        type="color"
        title={t("inspector.anyColor")}
        aria-label={t("inspector.anyColor")}
        value={shown ?? "#000000"}
        onchange={(e) => change({ color: e.target.value })}
      />
    </div>
    {#if !lit}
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
    {/if}
  </section>
{/if}

{#if !showLook}
<section>
  {#if isKey}
    <div class="tabs" class:three={holds} role="group" aria-label={t("inspector.when")}>
      {#each [["press", "inspector.onPress"], ["hold", "inspector.onHold"], ["double", "inspector.onDouble"]].filter(([id]) => holds || id !== "hold") as [id, title] (id)}
        <button class:on={when === id} aria-pressed={when === id} onclick={() => (when = id)}>
          {t(title)}{id !== "press" && binding[SLOTS[id]] ? " •" : ""}
        </button>
      {/each}
    </div>
  {/if}
  {#key when}
    <ActionFields
      action={binding[slot]}
      only={displayOnly ? ["clock", "monitor", "weather", "now_playing", "status", "value", "command"] : undefined}
      {profiles}
      {folders}
      onchange={(a) => onupdate({ [slot]: a })}
      onnewfolder={when === "press" ? onnewfolder : undefined}
      onicon={hasScreen && when === "press"
        ? (a, icon) => onupdate(binding.icon ? { action: a } : { action: a, icon })
        : undefined}
      onpreset={displayOnly ? undefined : ({ title, icon, action: a }) =>
        onupdate(
          when === "press"
            ? { action: a, icon, label: binding.label || (hasScreen ? title : undefined) }
            : { [slot]: a },
        )}
    />
  {/key}
</section>
{/if}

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
  .pages {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 3px;
    padding: 3px;
    margin: 0.9rem 0 1rem;
    border-radius: 10px;
    background: var(--bg);
  }
  .pages button {
    border-color: transparent;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
  }
  .pages .on {
    background: var(--control);
    border-color: var(--line);
    color: var(--text);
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
  .tabs.three {
    grid-template-columns: repeat(3, 1fr);
  }
  .tabs .on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .preview {
    display: block;
    width: 96px;
    margin: 0 auto 0.6rem;
    border-radius: 14px;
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

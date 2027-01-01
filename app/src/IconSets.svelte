<script>
  import { invoke } from "@tauri-apps/api/core";
  import { t } from "./i18n.svelte.js";

  let { onpick } = $props();

  // Only the pictures on show are read, so a pack of thousands stays light.
  const SHOWN = 60;

  let sets = $state.raw({});
  let chosen = $state();
  let search = $state("");
  let pictures = $state.raw([]);

  const names = $derived(Object.keys(sets));
  const found = $derived((sets[chosen] ?? []).filter((f) => title(f).toLowerCase().includes(search.toLowerCase())));

  const title = (file) => file.split("/").pop().replace(/\.[^.]+$/, "");

  async function refresh() {
    sets = await invoke("list_icons");
    if (!(chosen in sets)) chosen = Object.keys(sets)[0];
  }
  refresh();

  $effect(() => {
    const files = found.slice(0, SHOWN);
    let stale = false;
    Promise.all(files.map(async (file) => ({ file, url: await invoke("read_icon_file", { file }) }))).then(
      (read) => stale || (pictures = read.filter((p) => p.url)),
    );
    return () => (stale = true);
  });
</script>

{#if names.length}
  <div class="pair">
    <select aria-label={t("icons.set")} bind:value={chosen}>
      {#each names as name (name)}
        <option value={name}>{name.replace(/\.sdIconPack$/i, "") || t("icons.loose")}</option>
      {/each}
    </select>
    <input type="search" placeholder={t("icons.search")} bind:value={search} />
  </div>
  <div class="icons">
    {#each pictures as { file, url } (file)}
      <button aria-label={title(file)} title={title(file)} onclick={() => onpick(url)}>
        <img src={url} alt="" />
      </button>
    {/each}
  </div>
  {#if found.length > SHOWN}
    <small>{t("icons.more", { shown: SHOWN, total: found.length })}</small>
  {/if}
{/if}
<div class="row">
  <button onclick={() => invoke("open_icons")}>{t("icons.folder")}</button>
  <button onclick={refresh}>{t("icons.refresh")}</button>
</div>

<style>
  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0 0.5rem;
    margin-top: 0.75rem;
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
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    margin-top: 0.5rem;
  }
  img {
    width: 24px;
    height: 24px;
    object-fit: contain;
  }
</style>

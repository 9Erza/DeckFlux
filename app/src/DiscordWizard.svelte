<script>
  import { invoke } from "@tauri-apps/api/core";
  import { errorText, t } from "./i18n.svelte.js";

  let { settings, onchange } = $props();

  const APP_NAME = "DeckFlux Local";
  const REDIRECT_URI = "http://localhost";

  let clientId = $state("");
  let status = $state.raw({
    status: "not_configured",
    error: null,
    authorized: false,
    in_channel: false,
    member_count: 0,
    ping_ms: null,
    pipe_index: null,
  });
  let busy = $state(false);
  let copied = $state("");
  let localError = $state("");

  $effect(() => {
    clientId = settings?.client_id ?? "";
  });

  let trimmed = $derived(clientId.trim());
  let validId = $derived(/^\d{17,22}$/.test(trimmed));

  async function refreshStatus() {
    try {
      status = await invoke("discord_status");
    } catch (e) {
      localError = String(e);
    }
  }

  $effect(() => {
    refreshStatus();
    const timer = setInterval(refreshStatus, 1500);
    return () => clearInterval(timer);
  });

  async function copyText(key, value) {
    try {
      await navigator.clipboard.writeText(value);
      copied = key;
      setTimeout(() => {
        if (copied === key) copied = "";
      }, 1500);
    } catch {
      copied = "";
    }
  }

  function update(patch) {
    onchange({
      client_id: trimmed,
      show_members: true,
      show_avatars: true,
      hide_names: false,
      ...settings,
      ...patch,
    });
  }

  async function connect() {
    if (!validId || busy) return;
    busy = true;
    localError = "";
    try {
      update({ client_id: trimmed });
      await invoke("discord_connect", { clientId: trimmed });
    } catch (e) {
      localError = String(e);
    } finally {
      busy = false;
      await refreshStatus();
    }
  }

  async function disconnect() {
    if (busy) return;
    busy = true;
    localError = "";
    try {
      await invoke("discord_disconnect");
    } catch (e) {
      localError = String(e);
    } finally {
      busy = false;
      await refreshStatus();
    }
  }

  let statusKey = $derived(`discord.status.${status.status}`);
  let activeError = $derived(localError || status.error || "");
</script>

<div class="discord-wizard">
  <div class="discord-head">
    <strong>{t("discord.title")}</strong>
    <span class={`discord-badge${status.status === "ready" ? " ready" : ""}`} aria-live="polite">
      {t(statusKey)}
    </span>
  </div>

  {#if status.status === "ready" && status.in_channel}
    <small class="hint">
      {t("discord.inChannel", { count: status.member_count })}
      {#if status.ping_ms !== null} · {status.ping_ms} ms{/if}
    </small>
  {/if}

  {#if !status.authorized}
    <ol class="discord-steps">
      <li>
        <span>{t("discord.step1")}</span>
        <div class="discord-row">
          <button type="button" onclick={() => invoke("open_discord_portal")}>
            {t("discord.openPortal")}
          </button>
          <button type="button" onclick={() => copyText("name", APP_NAME)}>
            {copied === "name" ? t("discord.copied") : t("discord.copyName")}
          </button>
        </div>
        <small class="hint">{t("discord.nameHint")}</small>
      </li>
      <li>
        <span>{t("discord.step2")}</span>
        <div class="discord-row">
          <code>{REDIRECT_URI}</code>
          <button type="button" onclick={() => copyText("redirect", REDIRECT_URI)}>
            {copied === "redirect" ? t("discord.copied") : t("discord.copyRedirect")}
          </button>
        </div>
      </li>
      <li>
        <label>
          {t("discord.clientId")}
          <input
            type="text"
            inputmode="numeric"
            autocomplete="off"
            placeholder="123456789012345678"
            bind:value={clientId}
            onchange={() => {
              if (!trimmed || validId) update({ client_id: trimmed });
            }}
          />
        </label>
        {#if trimmed && !validId}
          <small class="discord-err" role="alert">{t("discord.invalidId")}</small>
        {/if}
        <small class="hint">{t("discord.testersHint")}</small>
      </li>
    </ol>
  {:else}
    <label>
      {t("discord.clientId")}
      <input type="text" inputmode="numeric" autocomplete="off" bind:value={clientId} disabled={busy} />
    </label>
  {/if}

  <div class="discord-actions">
    {#if !status.authorized}
      <button type="button" class="primary" disabled={!validId || busy} onclick={connect}>
        {busy ? t("discord.connecting") : t("discord.connect")}
      </button>
    {:else}
      <button type="button" disabled={!validId || busy} onclick={connect}>
        {t("discord.reconnect")}
      </button>
      <button type="button" disabled={busy} onclick={disconnect}>
        {t("discord.disconnect")}
      </button>
    {/if}
  </div>

  {#if activeError}
    <small class="discord-err" role="alert">{errorText(activeError)}</small>
  {/if}
  <small class="hint">{t("discord.lockHint")}</small>

  <details>
    <summary>{t("discord.privacy")}</summary>
    <label class="check">
      <input
        type="checkbox"
        checked={settings?.show_members ?? true}
        onchange={(e) => update({ show_members: e.target.checked })}
      />
      {t("discord.showMembers")}
    </label>
    <label class="check">
      <input
        type="checkbox"
        checked={settings?.show_avatars ?? true}
        disabled={!(settings?.show_members ?? true)}
        onchange={(e) => update({ show_avatars: e.target.checked })}
      />
      {t("discord.showAvatars")}
    </label>
    <label class="check">
      <input
        type="checkbox"
        checked={!!settings?.hide_names}
        onchange={(e) => update({ hide_names: e.target.checked })}
      />
      {t("discord.hideNames")}
    </label>
  </details>
</div>

<style>
  .discord-wizard {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    padding: 0.6rem;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .discord-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .discord-badge {
    font-size: 12px;
    padding: 0.1rem 0.45rem;
    border-radius: 999px;
    border: 1px solid var(--line);
    color: var(--muted);
    white-space: nowrap;
  }
  .discord-badge.ready {
    border-color: #16a34a;
    color: #22c55e;
  }
  .discord-steps {
    margin: 0;
    padding-left: 1.2rem;
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    font-size: 13px;
  }
  .discord-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem;
    margin-top: 0.25rem;
  }
  .discord-row code {
    font-size: 12px;
    padding: 0.15rem 0.35rem;
    border-radius: 4px;
    border: 1px solid var(--line);
  }
  .discord-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }
  .discord-wizard button {
    width: auto;
  }
  .discord-wizard details {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }
  .discord-wizard summary {
    cursor: pointer;
    font-size: 13px;
    color: var(--muted);
    padding: 0.25rem 0;
  }
  .discord-wizard .check {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 0.45rem;
    font-size: 13px;
    color: var(--text);
  }
  .discord-wizard .check input[type="checkbox"] {
    width: auto;
    flex: 0 0 auto;
    margin: 0;
  }
  .discord-wizard .hint {
    color: var(--muted);
    margin: 0;
  }
  .discord-err {
    color: #ef4444;
  }
</style>

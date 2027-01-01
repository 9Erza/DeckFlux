<script>
  // Takes a user through connecting each AI tool, one step at a time.
  import { invoke } from "@tauri-apps/api/core";
  import { errorText, t } from "./i18n.svelte.js";

  let { claude, onaction } = $props();

  const TOOLS = {
    claude: { name: "Claude Code", login: "claude auth login", get: "code.claude.com/docs/en/setup" },
    codex: { name: "Codex", login: "codex login", get: "developers.openai.com/codex/cli" },
    antigravity: { name: "Antigravity", login: "agy login", get: "antigravity.google/docs" },
    opencode: { name: "OpenCode", login: "opencode auth login", get: "opencode.ai/docs" },
  };

  let tools = $state.raw([]);
  let copied = $state("");

  async function check(refresh = false) {
    tools = await invoke("ai_status", { refresh });
  }

  $effect(() => {
    check();
    // Only while an answer is still on its way.
    const timer = setInterval(() => {
      if (tools.some((tool) => tool.checking)) check();
    }, 2000);
    return () => clearInterval(timer);
  });

  async function copy(text) {
    await navigator.clipboard.writeText(text);
    copied = text;
  }
</script>

<div class="ai-setup">
  <p class="hint">{t("ai.intro")}</p>
  {#each tools as tool (tool.id)}
    {@const about = TOOLS[tool.id]}
    {@const hooked = tool.id === "claude" ? claude.hooks : claude[tool.id]}
    {@const signedIn = !tool.checking && !tool.problem}
    <details>
      <summary>
        <strong>{about.name}</strong>
        <span class:done={signedIn && hooked}>
          {t("ai.progress", { done: [tool.installed, signedIn, hooked].filter(Boolean).length })}
        </span>
      </summary>
      <ol>
        <li>
          {tool.installed ? `✓ ${t("ai.installed")}` : t("ai.install", { url: about.get })}
        </li>
        <li>
          {#if signedIn}
            ✓ {t(tool.id === "opencode" ? "ai.signedInTokens" : "ai.signedIn")}
          {:else}
            {t("ai.signIn")}
            <span class="command">
              <code>{about.login}</code>
              <button type="button" onclick={() => copy(about.login)}>
                {copied === about.login ? t("ai.copied") : t("ai.copy")}
              </button>
              <button type="button" onclick={() => check(true)} disabled={tool.checking}>
                {tool.checking ? t("ai.checking") : t("ai.check")}
              </button>
            </span>
          {/if}
        </li>
        <li>
          {hooked ? "✓ " : ""}{t("ai.hooks")}
          <span class="command">
            <button type="button" onclick={() => onaction("ai_hooks", { tool: tool.id, install: !hooked })}>
              {t(hooked ? "app.agentsRemoveHooks" : "app.agentsInstallHooks", { name: about.name })}
            </button>
            {#if tool.id === "claude"}
              <button
                type="button"
                onclick={() => onaction(claude.statusline ? "remove_claude_statusline" : "install_claude_statusline")}
              >
                {t(claude.statusline ? "app.agentsRemoveStatusline" : "app.agentsInstallStatusline")}
              </button>
            {/if}
          </span>
          {#if tool.id === "codex"}<p class="hint">{t("ai.codexTrust")}</p>{/if}
          {#if tool.id === "antigravity"}<p class="hint">{t("ai.antigravityLimits")}</p>{/if}
          {#if tool.id === "opencode"}<p class="hint">{t("ai.opencodeNote")}</p>{/if}
        </li>
        <li>{t("ai.addKey")}</li>
      </ol>
    </details>
  {/each}
  {#if claude.stale}<p class="hint">{t("ai.staleHooks")}</p>{/if}
  {#if claude.error}<p class="hint">{errorText(claude.error)}</p>{/if}
</div>

<style>
  .ai-setup {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }
  details {
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 0.4rem 0.6rem;
  }
  summary {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
    cursor: pointer;
  }
  summary span {
    color: var(--muted);
    font-size: 12px;
  }
  summary span.done {
    color: #22c55e;
  }
  ol {
    padding-left: 1.2rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    font-size: 13px;
  }
  .command {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem;
    margin-top: 0.25rem;
  }
  button {
    width: auto;
  }
</style>

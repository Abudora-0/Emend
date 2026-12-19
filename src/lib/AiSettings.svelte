<script lang="ts">
  import { api, errorText, type AiProvider, type AiSettings } from "./api";
  import { app } from "./store.svelte";

  const PROVIDERS: { id: AiProvider; name: string; keys: string; note: string }[] = [
    { id: "groq", name: "Groq", keys: "console.groq.com/keys", note: "Asked first." },
    { id: "openrouter", name: "OpenRouter", keys: "openrouter.ai/keys", note: "Asked when Groq fails or has no key." },
  ];

  let typed = $state<Record<AiProvider, string>>({ groq: "", openrouter: "" });

  async function change(request: () => Promise<AiSettings>) {
    try {
      app.ai = await request();
      return true;
    } catch (e) {
      app.notify("error", errorText(e));
      return false;
    }
  }

  async function saveKey(id: AiProvider) {
    if (await change(() => api.aiAccount(id, typed[id], null))) typed[id] = "";
  }
</script>

<div class="row">
  <div class="grow">
    <div class="label" id="ai-l">Ask AI in Save Fix</div>
    <div class="hint">
      Sends a game's error, the shape of the values it names and the game's lines that set them to a free AI service, when
      you press Send. No dialogue and no whole save.
    </div>
  </div>
  <div class="seg" role="radiogroup" aria-labelledby="ai-l">
    {#each [[false, "Off"], [true, "On"]] as const as [on, label] (label)}
      <button role="radio" aria-checked={app.ai?.enabled === on} class:on={app.ai?.enabled === on} onclick={() => change(() => api.aiEnable(on))}>{label}</button>
    {/each}
  </div>
</div>

{#if app.ai?.enabled}
  {#each PROVIDERS as p (p.id)}
    {@const account = app.ai[p.id]}
    <div class="row provider">
      <div class="grow">
        <div class="label">{p.name}</div>
        <div class="hint">{p.note} Get a free key at <span class="mono">{p.keys}</span>.</div>
      </div>
      <div class="fields">
        {#if account.has_key}
          <div class="line">
            <span class="saved">Key saved</span>
            <button class="btn small ghost" onclick={() => change(() => api.aiAccount(p.id, "", null))}>Remove</button>
          </div>
        {:else}
          <form class="line" onsubmit={(e) => { e.preventDefault(); saveKey(p.id); }}>
            <input class="field" type="password" autocomplete="off" aria-label="{p.name} key" placeholder="Paste your key" bind:value={typed[p.id]} />
            <button class="btn small" disabled={!typed[p.id].trim()}>Save</button>
          </form>
        {/if}
        <input
          class="field"
          aria-label="{p.name} model"
          placeholder={account.default_model}
          value={account.model}
          onchange={(e) => change(() => api.aiAccount(p.id, null, e.currentTarget.value))}
        />
      </div>
    </div>
  {/each}
  <p class="hint">Keys are kept in Emend's settings folder on this PC. Leave the model blank to use the one shown.</p>
{/if}

<style>
  .row { display: flex; align-items: center; gap: 24px; padding: 16px 0; border-bottom: 1px solid var(--line-soft); }
  .grow { flex: 1; min-width: 0; }
  .label { font-size: 14px; font-weight: 600; }
  .hint { margin: 3px 0 0; font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  .fields { width: 290px; flex: none; display: flex; flex-direction: column; gap: 8px; }
  .line { display: flex; align-items: center; gap: 8px; min-height: 30px; }
  .line .field { flex: 1; }
  .saved { flex: 1; font-size: 13px; color: var(--progress); }
</style>

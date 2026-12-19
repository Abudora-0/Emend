<script lang="ts">
  import Fold from "./Fold.svelte";
  import Spinner from "./Spinner.svelte";
  import { api, errorText, type AiAnswer, type AiDraft } from "./api";
  import { app } from "./store.svelte";

  let { saveDir, installed, onchange }: { saveDir: string; installed: boolean; onchange: () => void } = $props();

  let draft = $state<AiDraft | null>(null);
  let answer = $state<AiAnswer | null>(null);
  let busy = $state<"reading" | "asking" | null>(null);
  let failure = $state<string | null>(null);
  let ownError = $state(false);

  async function prepare(error: string | null) {
    busy = "reading";
    failure = null;
    answer = null;
    try {
      draft = await api.aiPrepare(saveDir, error);
      ownError = !draft.error;
    } catch (e) {
      failure = errorText(e);
    } finally {
      busy = null;
    }
  }

  async function send() {
    if (!draft) return;
    busy = "asking";
    failure = null;
    try {
      answer = await api.aiAsk(saveDir, draft.request);
    } catch (e) {
      failure = errorText(e);
    } finally {
      busy = null;
    }
  }

  async function apply() {
    if (!answer) return;
    try {
      await api.aiApply(saveDir, answer.steps.map((s) => s.step));
      app.notify("ok", "Repair added. Start the game and load a save.");
      close();
      onchange();
    } catch (e) {
      failure = errorText(e);
    }
  }

  async function remove() {
    try {
      await api.aiRemove(saveDir);
      app.notify("ok", "Repair removed.");
      onchange();
    } catch (e) {
      failure = errorText(e);
    }
  }

  function close() {
    draft = null;
    answer = null;
    failure = null;
  }
</script>

<div class="card">
  <div class="head">
    <span class="title">Ask AI</span>
    <span class="tag">{installed ? "Repair in place" : "Goes online"}</span>
  </div>
  <p>For errors Emend cannot fix by itself. You see what is sent before it goes, and nothing changes until you approve the steps.</p>

  {#if installed}
    <div class="act">
      <button class="btn small" onclick={remove}>Remove the repair</button>
      <span class="hint">If the game shows a new error, ask again and the next repair is added to this one.</span>
    </div>
  {/if}

  {#if !app.ai?.enabled}
    <div class="act">
      <button class="btn small" onclick={() => (app.screen = "settings")}>Turn it on in Settings</button>
    </div>
  {:else if !draft}
    <div class="act">
      <button class="btn small primary" onclick={() => prepare(null)} disabled={busy !== null}>
        {#if busy === "reading"}<Spinner size={13} /> Reading...{:else}Review what will be sent{/if}
      </button>
    </div>
  {:else if !answer}
    {#if ownError}
      <label>
        <span class="hint">{draft.request ? "Error" : "No error file was found in the game folder. Paste the error the game showed."}</span>
        <textarea class="field" rows="6" bind:value={draft.error}></textarea>
      </label>
      <div class="act">
        <button class="btn small" onclick={() => prepare(draft!.error)} disabled={!draft.error.trim() || busy !== null}>Use this error</button>
      </div>
    {/if}
    {#if draft.request}
      <label>
        <span class="hint">This is sent, and nothing else from your PC. You can edit it.</span>
        <textarea class="field" rows="12" spellcheck="false" bind:value={draft.request}></textarea>
      </label>
      <Fold title="Instructions sent with it"><pre>{draft.instructions}</pre></Fold>
      <div class="act">
        <button class="btn small primary" onclick={send} disabled={busy !== null || !draft.request.trim()}>
          {#if busy === "asking"}<Spinner size={13} /> Waiting for an answer...{:else}Send{/if}
        </button>
        <button class="btn small ghost" onclick={close} disabled={busy !== null}>Cancel</button>
        {#if !ownError}<button class="link" onclick={() => (ownError = true)}>Use a different error</button>{/if}
      </div>
    {/if}
  {:else}
    <p><b>{answer.provider}:</b> {answer.explanation}</p>
    {#if answer.steps.length}
      <ol>
        {#each answer.steps as s, i (i)}<li>{s.text}</li>{/each}
      </ol>
      <p class="hint">Emend adds one file to the game folder that does these steps when a save loads. Saves are not changed. The AI can be wrong, so keep an eye on your progress afterwards.</p>
    {/if}
    <div class="act">
      {#if answer.steps.length}<button class="btn small primary" onclick={apply}>Add this repair</button>{/if}
      <button class="btn small ghost" onclick={close}>Discard</button>
    </div>
  {/if}

  {#if failure}<p class="error">{failure}</p>{/if}
</div>

<style>
  .card { padding: 16px; border-radius: 8px; background: var(--card); border: 1px solid var(--line); display: flex; flex-direction: column; gap: 10px; flex: none; }
  p { margin: 0; font-size: 13px; line-height: 1.55; color: var(--text-soft); }
  .head { display: flex; align-items: center; gap: 10px; }
  .title { font-weight: 700; font-size: 14px; }
  .tag { margin-left: auto; padding: 2px 9px; border-radius: 999px; font-size: 11.5px; font-weight: 600; background: var(--well); color: var(--route); }
  .act { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .hint { font-size: 12.5px; line-height: 1.5; color: var(--muted); }
  label { display: flex; flex-direction: column; gap: 6px; }
  textarea { height: auto; padding: 8px 10px; line-height: 1.5; font-size: 12px; resize: vertical; }
  pre { margin: 0; white-space: pre-wrap; font-family: var(--mono); font-size: 11.5px; line-height: 1.5; color: var(--muted); }
  ol { margin: 0; padding: 10px 10px 10px 34px; max-height: 200px; overflow: auto; border-radius: 6px; background: var(--well); font-family: var(--mono); font-size: 12px; line-height: 1.7; }
  .link { border: 0; background: none; padding: 0; font-size: 12.5px; color: var(--muted); text-decoration: underline; text-underline-offset: 3px; }
  .link:hover { color: var(--text); }
  .error { color: #ffd0d0; }
</style>

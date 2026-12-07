<script lang="ts">
  import { tick } from "svelte";
  import { app } from "./store.svelte";

  let okButton = $state<HTMLButtonElement>();
  const q = $derived(app.question);

  $effect(() => {
    if (q) tick().then(() => okButton?.focus());
  });

  function onKey(e: KeyboardEvent) {
    if (!q) return;
    // Keep screen shortcuts (Ctrl Enter to write, Escape to go back) away while asking.
    const plain = !e.ctrlKey && !e.altKey && !e.metaKey && ["Tab", "Enter", " "].includes(e.key);
    if (!plain) e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      q.answer(false);
    }
  }
</script>

<svelte:window onkeydowncapture={onKey} />

{#if q}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && q.answer(false)}>
    <div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="ask-h" aria-describedby="ask-d">
      <div id="ask-h" class="h">{q.title}</div>
      <p id="ask-d">{q.text}</p>
      <div class="actions">
        <button class="btn" onclick={() => q.answer(false)}>Cancel</button>
        <button class="btn primary" class:danger={q.danger} bind:this={okButton} onclick={() => q.answer(true)}>{q.ok}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; background: rgba(10, 12, 24, 0.6); display: grid; place-items: center; z-index: 60; }
  .dialog { width: 440px; display: flex; flex-direction: column; gap: 10px; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 16px; padding: 20px 22px 18px; box-shadow: 0 18px 50px rgba(0, 0, 0, 0.45); }
  .h { font-weight: 700; font-size: 16px; }
  p { margin: 0; font-size: 13.5px; line-height: 1.55; color: var(--text-soft); }
  .actions { margin-top: 8px; display: flex; justify-content: flex-end; gap: 10px; }
  .danger { background: var(--butter); color: var(--on-bone); }
</style>

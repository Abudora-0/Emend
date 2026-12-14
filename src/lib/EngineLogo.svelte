<script lang="ts">
  import renpy from "../assets/engines/renpy.svg";
  import rpgmaker from "../assets/engines/rpgmaker.svg";
  import unity from "../assets/engines/unity.svg";
  import { initial } from "./format";

  let { engine = "", name = "?", size = 36 }: { engine?: string; name?: string; size?: number } = $props();

  const logo = $derived(
    engine.startsWith("Ren'Py")
      ? { src: renpy, color: null, crop: false }
      : engine.startsWith("RPG Maker")
        ? { src: rpgmaker, color: "var(--text)", crop: true }
        : engine.includes("Unity")
          ? { src: unity, color: "var(--text)", crop: false }
          : null,
  );
</script>

<span class="logo" style:width="{size}px" style:height="{size}px" title={engine}>
  {#if logo && !logo.color}
    <!-- Two colours of its own, so it cannot be tinted through a mask. -->
    <img class="own" src={logo.src} alt="" />
  {:else if logo}
    <span class="mark" class:crop={logo.crop} style:mask-image={`url("${logo.src}")`} style:background-color={logo.color}></span>
  {:else}
    <span class="letter" style:font-size="{Math.round(size * 0.42)}px">{initial(name)}</span>
  {/if}
</span>

<style>
  .logo { flex: none; display: grid; place-items: center; border-radius: 8px; background: var(--raised); border: 1px solid var(--line-strong); overflow: hidden; }
  .mark { width: 58%; height: 58%; mask-position: center; mask-repeat: no-repeat; mask-size: contain; }
  .own { width: 80%; height: 80%; object-fit: contain; }
  /* The full wordmark is unreadable this small, so only its "RPG" shows. */
  .mark.crop { width: 82%; height: auto; aspect-ratio: 70 / 29; mask-size: 300% auto; mask-position: left center; }
  .letter { font-family: var(--display); font-weight: 600; color: var(--text-soft); }
</style>

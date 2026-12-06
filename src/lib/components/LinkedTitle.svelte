<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { toast } from "$lib/stores.svelte";

  // A log row's title with its source URL beneath, opening in the browser.
  // With no title the URL stands in as the main line; with no URL, only the
  // title shows.
  let { title, url }: { title: string; url: string | null } = $props();

  const open = (u: string) =>
    openUrl(u).catch((e) => toast(`Couldn't open the link: ${e}`, "error"));
</script>

{#if title}<span class="line">{title}</span>{/if}
{#if url}
  <button class="line url" class:main={!title} onclick={() => open(url)}>{url}</button>
{/if}

<style>
  .line {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .url {
    max-width: 100%;
    font: inherit;
    font-size: 11px;
    color: var(--muted);
    background: none;
    border: none;
    padding: 0;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
  }

  .url.main {
    font-size: inherit;
    color: inherit;
  }

  .url:hover {
    color: var(--accent);
    text-decoration: underline;
  }
</style>

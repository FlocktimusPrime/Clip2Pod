<script lang="ts">
  import * as api from "$lib/api";
  import { ariaSort, sortIndicator, sortRows, toggleSort, type SortState } from "$lib/sort";
  import { app, toast } from "$lib/stores.svelte";
  import type { AuthorEntry, AuthorGender } from "$lib/types";
  import Modal from "./Modal.svelte";

  type Col = "name" | "uses" | "last_used";

  let authors = $state<AuthorEntry[]>([]);
  let search = $state("");
  let selected = $state<Set<string>>(new Set());
  let sort = $state<SortState<Col>>(null);
  // "Delete selected" needs a second click; any change to the selection resets it.
  let confirmDelete = $state(false);

  $effect(() => {
    api.listAuthors().then((list) => (authors = list));
  });

  const filtered = $derived(
    authors.filter((a) => a.name.toLowerCase().includes(search.trim().toLowerCase())),
  );
  const sorted = $derived(sortRows(filtered, sort, (a, key: Col) => a[key]));
  const staleCount = $derived(authors.filter((a) => a.stale).length);

  const genders: AuthorGender[] = ["Unknown", "Male", "Female"];
  const fmtDate = (iso: string) => new Date(iso).toLocaleDateString();

  async function refresh() {
    authors = await api.listAuthors();
  }

  async function setGender(name: string, gender: AuthorGender) {
    await api.updateAuthorGender(name, gender);
    await refresh();
  }

  function select(names: Iterable<string>) {
    selected = new Set(names);
    confirmDelete = false;
  }

  async function deleteSelected() {
    if (!confirmDelete) {
      confirmDelete = true;
      return;
    }
    const names = [...selected];
    for (const name of names) await api.deleteAuthor(name);
    select([]);
    await refresh();
    toast(`Deleted ${names.length} ${names.length === 1 ? "author" : "authors"}`);
  }

  async function rename(oldName: string, e: Event) {
    const newName = (e.currentTarget as HTMLInputElement).value.trim();
    if (!newName || newName === oldName) {
      (e.currentTarget as HTMLInputElement).value = oldName;
      return;
    }
    await api.renameAuthor(oldName, newName);
    await refresh();
    toast(`Renamed to "${newName}"`);
  }

  async function remove(name: string) {
    await api.deleteAuthor(name);
    select([...selected].filter((n) => n !== name));
    await refresh();
  }

  function toggleSelect(name: string) {
    const next = new Set(selected);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    select(next);
  }

  const mergePair = $derived([...selected]);

  async function merge(primary: string, other: string) {
    await api.mergeAuthors(primary, other);
    select([]);
    await refresh();
    toast(`Merged into "${primary}"`);
  }
</script>

<Modal title="Manage Author Genders" onclose={() => (app.dialog = null)}>
  <p class="hint">
    Remembered when you narrate an article with a gender picked. Pick a new
    gender here to correct one; select two rows to merge byline variants of the
    same person. Stale means narrated once and not in the last 90 days.
  </p>

  <div class="toolbar">
    <input
      class="field"
      aria-label="Search authors"
      placeholder="Search author name…"
      bind:value={search}
    />
    <button
      class="btn"
      disabled={staleCount === 0}
      onclick={() => select(authors.filter((a) => a.stale).map((a) => a.name))}
    >
      Select stale ({staleCount})
    </button>
    {#if selected.size > 0}
      <button class="btn" class:danger={confirmDelete} onclick={deleteSelected}>
        {confirmDelete
          ? `Delete ${selected.size} ${selected.size === 1 ? "author" : "authors"}? Confirm`
          : `Delete selected (${selected.size})`}
      </button>
    {/if}
  </div>

  {#if mergePair.length === 2}
    <div class="merge-bar" role="group" aria-label="Merge selected authors">
      <span>Merge into:</span>
      <button class="btn" onclick={() => merge(mergePair[0], mergePair[1])}>
        “{mergePair[0]}”
      </button>
      <button class="btn" onclick={() => merge(mergePair[1], mergePair[0])}>
        “{mergePair[1]}”
      </button>
    </div>
  {/if}

  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th aria-label="Select"></th>
          {@render sortTh("name", "Author")}
          <th>Gender</th>
          {@render sortTh("uses", "Uses")}
          {@render sortTh("last_used", "Last used")}
          <th aria-label="Delete"></th>
        </tr>
      </thead>
      <tbody>
        {#each sorted as a (a.name)}
          <tr>
            <td>
              <input
                type="checkbox"
                checked={selected.has(a.name)}
                onchange={() => toggleSelect(a.name)}
                aria-label={`Select ${a.name}`}
              />
            </td>
            <td>
              <input
                class="field name"
                value={a.name}
                onchange={(e) => rename(a.name, e)}
                aria-label={`Rename ${a.name}`}
              />
            </td>
            <td>
              <div class="seg" role="group" aria-label={`Gender for ${a.name}`}>
                {#each genders as g (g)}
                  <button
                    class="seg-cell"
                    class:active={a.gender === g}
                    aria-pressed={a.gender === g}
                    onclick={() => setGender(a.name, g)}
                  >
                    {g === "Unknown" ? "UNK" : g === "Male" ? "M" : "F"}
                  </button>
                {/each}
              </div>
            </td>
            <td class="num">{a.uses}</td>
            <td class="num" class:stale={a.stale}>{fmtDate(a.last_used)}</td>
            <td>
              <button class="btn" onclick={() => remove(a.name)} aria-label={`Delete ${a.name}`}>
                Delete
              </button>
            </td>
          </tr>
        {:else}
          <tr><td colspan="6" class="empty">No recognized authors yet.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
</Modal>

{#snippet sortTh(key: Col, label: string)}
  <th aria-sort={ariaSort(sort, key)}>
    <button class="th-sort" onclick={() => (sort = toggleSort(sort, key))}>
      {label} <span class="arrow">{sortIndicator(sort, key)}</span>
    </button>
  </th>
{/snippet}

<style>
  .hint {
    font-size: 12px;
    color: var(--muted);
    margin: 0 0 10px;
  }

  .toolbar {
    display: flex;
    gap: 8px;
    margin-bottom: 10px;
  }

  .toolbar .field {
    flex: 1;
    min-width: 0;
  }

  .toolbar .btn {
    white-space: nowrap;
  }

  .btn.danger {
    color: var(--danger);
    border-color: var(--danger);
  }

  .th-sort {
    font: inherit;
    letter-spacing: inherit;
    text-transform: inherit;
    color: inherit;
    background: none;
    border: none;
    padding: 0;
    cursor: pointer;
  }

  .arrow {
    color: var(--accent);
  }

  .num {
    font-family: var(--mono);
    font-size: 11.5px;
    white-space: nowrap;
  }

  .stale {
    color: var(--muted);
  }

  .merge-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
    font-size: 12.5px;
  }

  .table-wrap {
    overflow: auto;
    max-height: 52vh;
    border: 1px solid var(--line-soft);
    border-radius: 4px;
  }

  .name {
    width: 100%;
    border: none;
    background: none;
  }

  .seg {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 4px;
    overflow: hidden;
    width: fit-content;
  }

  .seg-cell {
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.1em;
    padding: 4px 10px;
    background: var(--panel-raised);
    color: var(--muted);
    border: none;
    cursor: pointer;
  }

  .seg-cell.active {
    background: var(--accent);
    color: var(--accent-ink);
  }

  input[type="checkbox"] {
    accent-color: var(--accent);
  }

  .empty {
    color: var(--muted);
    text-align: center;
    padding: 18px;
  }
</style>

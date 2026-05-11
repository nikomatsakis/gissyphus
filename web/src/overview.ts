// Overview iframe — browsable tree of threads with fuzzy search and filters

interface ActivityItem {
  repo: string;
  subject_type: string;
  subject_number: number | null;
  subject_title: string;
  reason: string;
  unread: boolean;
  updated_at: string;
  new_event_count: number;
  note_summary: string | null;
  subject_status: string | null;
  labels: string[];
  unread_events: number;
  has_follow_up: boolean;
  triage_summary: string | null;
  queue_reasons: string[];
  from_notification: boolean;
  snoozed_until: string | null;
}

interface NoteItem {
  scope: string;
  summary: string;
  details: string;
}

interface ApiResponse {
  threads: ActivityItem[];
  notes: NoteItem[];
}

// --- State ---
let allThreads: ActivityItem[] = [];
let allNotes: NoteItem[] = [];
let selectedScope: string | null = null;

const searchInput = document.getElementById("search") as HTMLInputElement;
const treeEl = document.getElementById("tree")!;

// --- Fuzzy search ---
function fuzzyMatch(text: string, query: string): boolean {
  const lower = text.toLowerCase();
  const q = query.toLowerCase();
  let qi = 0;
  for (let i = 0; i < lower.length && qi < q.length; i++) {
    if (lower[i] === q[qi]) qi++;
  }
  return qi === q.length;
}

// --- Filters ---
function getActiveFilters(): Set<string> {
  const active = new Set<string>();
  document.querySelectorAll<HTMLInputElement>(".filters input:checked").forEach((cb) => {
    active.add(cb.dataset.filter!);
  });
  return active;
}

function threadMatchesFilters(t: ActivityItem, filters: Set<string>): boolean {
  // If no filters checked, show everything
  if (filters.size === 0) return true;
  let match = false;
  // Any matching filter includes the thread
  if (filters.has("unread") && t.unread_events > 0) match = true;
  if (filters.has("review_requested") && (t.reason === "review_requested" || t.queue_reasons.includes("review_requested"))) match = true;
  if (filters.has("assigned") && (t.reason === "assign" || t.queue_reasons.includes("assigned"))) match = true;
  if (filters.has("follow_up") && t.has_follow_up) match = true;
  if (filters.has("issues") && t.subject_type === "Issue") match = true;
  if (filters.has("prs") && (t.subject_type === "PullRequest" || t.subject_type === "PR")) match = true;
  return match;
}

// --- Build tree ---
interface TreeOrg {
  name: string;
  scope: string;
  repos: Map<string, TreeRepo>;
  note: NoteItem | undefined;
}
interface TreeRepo {
  name: string;
  scope: string;
  threads: TreeThread[];
  note: NoteItem | undefined;
}
interface TreeThread {
  item: ActivityItem;
  scope: string;
  note: NoteItem | undefined;
}

function buildTree(threads: ActivityItem[], notes: NoteItem[], query: string, filters: Set<string>): TreeOrg[] {
  const noteMap = new Map<string, NoteItem>();
  for (const n of notes) noteMap.set(n.scope, n);

  const orgs = new Map<string, TreeOrg>();

  for (const t of threads) {
    if (!threadMatchesFilters(t, filters)) continue;

    const scope = t.subject_number ? `github:${t.repo}#${t.subject_number}` : `github:${t.repo}`;
    const searchText = `${t.repo} ${t.subject_title} #${t.subject_number ?? ""}`;
    if (query && !fuzzyMatch(searchText, query)) continue;

    const parts = t.repo.split("/");
    const orgName = parts[0];
    const repoName = parts.slice(1).join("/");
    const orgScope = `github:${orgName}`;
    const repoScope = `github:${t.repo}`;

    if (!orgs.has(orgName)) {
      orgs.set(orgName, { name: orgName, scope: orgScope, repos: new Map(), note: noteMap.get(orgScope) });
    }
    const org = orgs.get(orgName)!;
    if (!org.repos.has(repoName)) {
      org.repos.set(repoName, { name: repoName, scope: repoScope, threads: [], note: noteMap.get(repoScope) });
    }
    org.repos.get(repoName)!.threads.push({ item: t, scope, note: noteMap.get(scope) });
  }

  return Array.from(orgs.values());
}

function render(): void {
  const query = searchInput.value.trim();
  const filters = getActiveFilters();
  const tree = buildTree(allThreads, allNotes, query, filters);

  treeEl.innerHTML = "";

  if (tree.length === 0) {
    treeEl.innerHTML = '<div class="empty-state">No matching threads.</div>';
    return;
  }

  for (const org of tree) {
    const orgNode = el("div", "tree-node");
    orgNode.appendChild(makeLabel(org.name, org.scope));
    if (org.note) orgNode.appendChild(makeNotePreview(org.note));

    for (const [, repo] of org.repos) {
      const repoNode = el("div", "tree-node");
      repoNode.appendChild(makeLabel(repo.name, repo.scope));
      if (repo.note) repoNode.appendChild(makeNotePreview(repo.note));

      for (const thread of repo.threads) {
        const threadNode = el("div", "tree-node");
        const label = makeLabel(
          `#${thread.item.subject_number ?? "?"}`,
          thread.scope,
          thread.item.subject_title,
          thread.item,
        );
        threadNode.appendChild(label);
        if (thread.note) threadNode.appendChild(makeNotePreview(thread.note));
        repoNode.appendChild(threadNode);
      }
      orgNode.appendChild(repoNode);
    }
    treeEl.appendChild(orgNode);
  }
}

function makeLabel(name: string, scope: string, title?: string, item?: ActivityItem): HTMLElement {
  const label = el("div", "tree-label");
  if (scope === selectedScope) label.classList.add("selected");

  const nameSpan = el("span", "scope-name");
  nameSpan.textContent = name;
  label.appendChild(nameSpan);

  if (item) {
    if (item.unread_events > 0) label.appendChild(badge("●", "badge-unread"));
    if (item.has_follow_up) label.appendChild(badge("⚑", "badge-follow-up"));
  }

  if (title) {
    const titleSpan = el("span", "thread-title");
    titleSpan.textContent = title;
    label.appendChild(titleSpan);
  }

  label.addEventListener("click", () => {
    selectedScope = scope;
    window.parent.postMessage({ type: "scope-selected", scope }, "*");
    render(); // update selection highlight
  });

  return label;
}

function makeNotePreview(note: NoteItem): HTMLElement {
  const div = el("div", "note-preview");
  div.textContent = `📝 ${note.summary}`;
  return div;
}

function badge(text: string, cls: string): HTMLElement {
  const span = el("span", `badge ${cls}`);
  span.textContent = text;
  return span;
}

function el(tag: string, className?: string): HTMLElement {
  const e = document.createElement(tag);
  if (className) e.className = className;
  return e;
}

// --- Fetch and render ---
async function load(): Promise<void> {
  try {
    const resp = await fetch("/api/threads");
    const data: ApiResponse = await resp.json();
    allThreads = data.threads;
    allNotes = data.notes;
    render();
  } catch (err) {
    treeEl.innerHTML = `<div class="empty-state">Failed to load: ${err}</div>`;
  }
}

// --- Event listeners ---
searchInput.addEventListener("input", render);
document.querySelectorAll<HTMLInputElement>(".filters input").forEach((cb) => {
  cb.addEventListener("change", render);
});

// Reload when parent signals data may have changed
window.addEventListener("message", (e) => {
  if (e.data?.type === "refresh-overview") load();
});

// SSE: reload when server signals DB changed
const events = new EventSource("/api/events");
events.addEventListener("message", () => load());

load();

import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, CircleAlert, Info, TriangleAlert, CircleCheck } from "lucide-react";
import {
  Button,
  Checkbox,
  EmptyState,
  Glass,
  Segmented,
  SelectField,
  TextField,
} from "@tonearm/design";
import { api, errorMessage, formatDate } from "../api";
import type { Finding, FindingGroup, HealthQuery, HealthReport, Severity } from "../management";
import { useScanEnd } from "../useScanEnd";

const PAGE = 100;

const kinds: Record<string, string> = {
  unavailableRoot: "Folder unavailable",
  unreadable: "Unreadable file",
  incompleteTags: "Incomplete tags",
  inconsistentTags: "Inconsistent tags",
  trackGap: "Missing tracks",
  discGap: "Missing disc",
  duplicateFile: "Exact copy",
  clipping: "Clipping",
  missingArtwork: "No artwork",
  smallArtwork: "Small artwork",
  missingLyrics: "No lyrics",
  alternateEncoding: "Another encoding",
  possibleLossySource: "Lossy source",
};
const severities: Record<Severity, { one: string; many: string; icon: typeof Info }> = {
  error: { one: "Error", many: "Errors", icon: CircleAlert },
  warning: { one: "Warning", many: "Warnings", icon: TriangleAlert },
  info: { one: "Information", many: "Information", icon: Info },
};

/** What was found, without claiming more than the evidence does. */
function kindLabel(f: Finding) {
  const label = kinds[f.kind] ?? f.kind;
  return f.uncertain ? `Possible: ${label.toLowerCase()}` : label;
}

const isGroup = (item: Finding | FindingGroup): item is FindingGroup => "filter" in item;
const findingCount = (n: number) => `${n.toLocaleString()} ${n === 1 ? "finding" : "findings"}`;

function groupTitle(group: FindingGroup, by: HealthQuery["groupBy"]) {
  const { example } = group;
  if (by === "severity") return severities[example.severity].many;
  if (by === "album") return example.album ?? "Not on an album";
  return example.folder || "Top of the library folder";
}

/** Findings about files and tags, grouped first and then one by one. */
export function Health({ onOpenAlbum }: { onOpenAlbum: (id: number) => void }) {
  const [groupBy, setGroupBy] = useState<HealthQuery["groupBy"]>("severity");
  const [filters, setFilters] = useState({ severity: "", kind: "", dismissed: false });
  const [typed, setTyped] = useState("");
  const [search, setSearch] = useState("");
  const [open, setOpen] = useState<FindingGroup | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), 300);
    return () => clearTimeout(timer);
  }, [typed]);

  const change = (next: Partial<typeof filters>) => {
    setOpen(null);
    setFilters({ ...filters, ...next });
  };
  const query: HealthQuery = {
    groupBy: open ? "none" : groupBy,
    search,
    ...filters,
    ...open?.filter,
  };
  return (
    <div className="admin-stack">
      <div className="admin-health-filters">
        <Segmented
          label="Group findings by"
          value={groupBy}
          onChange={(by) => {
            setOpen(null);
            setGroupBy(by);
          }}
          options={[
            { value: "severity", label: "Severity" },
            { value: "folder", label: "Folder" },
            { value: "album", label: "Album" },
            { value: "none", label: "Not grouped" },
          ]}
        />
        <SelectField
          label="Severity"
          value={filters.severity}
          onChange={(e) => change({ severity: e.target.value })}
          options={[
            { value: "", label: "All" },
            ...Object.entries(severities).map(([value, s]) => ({ value, label: s.many })),
          ]}
        />
        <SelectField
          label="Finding"
          value={filters.kind}
          onChange={(e) => change({ kind: e.target.value })}
          options={[
            { value: "", label: "All" },
            ...Object.entries(kinds).map(([value, label]) => ({ value, label })),
          ]}
        />
        <TextField
          label="Search paths and evidence"
          type="search"
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
        />
        <Checkbox
          label="Show dismissed"
          checked={filters.dismissed}
          onChange={(e) => change({ dismissed: e.target.checked })}
        />
      </div>
      {open && (
        <div className="admin-row admin-row--start">
          <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={() => setOpen(null)}>
            All groups
          </Button>
          <h2 className="ta-title admin-path">{groupTitle(open, groupBy)}</h2>
        </div>
      )}
      <Findings
        key={JSON.stringify(query)}
        query={query}
        onOpen={setOpen}
        onOpenAlbum={onOpenAlbum}
      />
    </div>
  );
}

function Findings({
  query,
  onOpen,
  onOpenAlbum,
}: {
  query: HealthQuery;
  onOpen: (g: FindingGroup) => void;
  onOpenAlbum: (id: number) => void;
}) {
  const [report, setReport] = useState<HealthReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const version = useRef(0);
  // The parent mounts a new list for every query, so this never changes.
  const [fixed] = useState(query);

  const load = useCallback(
    async (offset: number, limit = PAGE) => {
      const v = ++version.current;
      try {
        const next = await api.health({ ...fixed, offset, limit });
        if (v !== version.current) return;
        setReport((old) =>
          offset && old ? { ...next, items: [...old.items, ...next.items] } : next,
        );
        setError(null);
      } catch (e) {
        if (v === version.current) setError(errorMessage(e));
      }
    },
    [fixed],
  );
  useEffect(() => {
    const first = setTimeout(() => void load(0), 0);
    return () => clearTimeout(first);
  }, [load]);
  useScanEnd(() => {
    setStatus(null);
    void load(0, Math.min(500, Math.max(PAGE, report?.items.length ?? 0)));
  });

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const dismiss = (id: string) =>
    run(async () => {
      await api.dismissFinding(id, !fixed.dismissed);
      setReport(
        (r) =>
          r && {
            ...r,
            items: r.items.filter((i) => isGroup(i) || i.id !== id),
            total: r.total - 1,
            findings: r.findings - 1,
          },
      );
    });
  const rescan = (f: Finding) =>
    run(async () => {
      await api.startScan(true, { rootId: f.rootId, path: f.folder });
      setStatus(`Scanning ${f.folder || "the library folder"}. The list updates when it finishes.`);
    });

  if (!report)
    return error ? (
      <p className="admin-error" role="alert">
        {error}
      </p>
    ) : (
      <p role="status" className="ta-secondary">
        Loading…
      </p>
    );
  return (
    <>
      <p className="ta-secondary">
        {findingCount(report.findings)}
        {report.lastScanAt
          ? ` · Last completed scan ${formatDate(report.lastScanAt)}`
          : " · No scan has finished yet"}
      </p>
      {status && <p role="status">{status}</p>}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {report.items.length === 0 && (
        <EmptyState
          icon={<CircleCheck size={22} />}
          title={fixed.dismissed ? "Nothing dismissed here" : "Nothing found"}
          body={
            report.lastScanAt
              ? "No findings match these filters."
              : "Scan the library on the Folders & scans page to check it."
          }
        />
      )}
      {report.items.length > 0 && (
        <Glass className="admin-panel admin-panel--flush">
          <ul className="admin-findings" role="list" aria-label="Findings">
            {report.items.map((item) => {
              const f = isGroup(item) ? item.example : item;
              const Icon = severities[f.severity].icon;
              if (isGroup(item)) {
                const title = groupTitle(item, fixed.groupBy);
                return (
                  <li key={JSON.stringify(item.filter)}>
                    <button
                      type="button"
                      className="admin-finding admin-finding--group"
                      onClick={() => onOpen(item)}
                    >
                      <Icon size={18} aria-hidden="true" />
                      <span className="admin-finding__text">
                        <strong>{title}</strong>
                        <span className="ta-secondary">
                          For example: {kindLabel(f)}. {f.evidence}
                        </span>
                      </span>
                      <span className="ta-data ta-secondary">{findingCount(item.count)}</span>
                    </button>
                  </li>
                );
              }
              return (
                <li key={item.id} className="admin-finding">
                  <Icon size={18} role="img" aria-label={severities[f.severity].one} />
                  <div className="admin-finding__text">
                    <strong>{kindLabel(f)}</strong>
                    <span>{f.evidence}</span>
                    <span className="ta-data ta-secondary admin-path">{f.path}</span>
                    {f.relatedPath && (
                      <span className="ta-data ta-secondary admin-path">and {f.relatedPath}</span>
                    )}
                    <div className="admin-row admin-row--start">
                      {f.albumId != null && (
                        <Button
                          size="sm"
                          variant="ghost"
                          aria-label={`Open album ${f.album ?? ""}`}
                          onClick={() => f.albumId != null && onOpenAlbum(f.albumId)}
                        >
                          Open album
                        </Button>
                      )}
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy}
                        aria-label={`Rescan the folder of ${f.path}`}
                        onClick={() => void rescan(f)}
                      >
                        Rescan folder
                      </Button>
                      {item.id && (
                        <Button
                          size="sm"
                          variant="ghost"
                          disabled={busy}
                          aria-label={`${fixed.dismissed ? "Restore" : "Dismiss"} ${kindLabel(f)} for ${f.path}`}
                          onClick={() => item.id && void dismiss(item.id)}
                        >
                          {fixed.dismissed ? "Restore" : "Dismiss"}
                        </Button>
                      )}
                    </div>
                  </div>
                </li>
              );
            })}
          </ul>
        </Glass>
      )}
      {report.items.length < report.total && (
        <div className="admin-row admin-row--center">
          <Button
            variant="ghost"
            disabled={busy}
            onClick={() => void run(() => load(report.items.length))}
          >
            Show more ({(report.total - report.items.length).toLocaleString()} left)
          </Button>
        </div>
      )}
    </>
  );
}

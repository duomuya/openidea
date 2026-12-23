/**
 * Multi-language finder and editor: indexes the multi-language resources of an NCC Home
 * (langlib jars, resources/lang patch files, front-end standard JSON), searches by keyword
 * and edits hits (jar entries are saved as a HOME patch).
 */
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Channel } from "@tauri-apps/api/core";
import { formatMessage, tx } from "@/platform/i18n";
import {
  call,
  commands,
  nextRequestId,
  type LangHit,
  type LangIndexSummary,
  type LangMatch,
  type LangSearchType,
  type LangSource,
} from "@/platform/ipc";
import { open as openFileDialog, save as saveFileDialog } from "@/platform/dialog";
import { ipcPath } from "@/platform/paths";
import { writeClipboardText } from "@/platform/clipboard";
import { useProject } from "@/platform/project";
import { confirm, showError } from "@/workbench/messages";
import { Button, Dialog, Input, Select, Spinner, T } from "@/ui";
import { langDisplayName, langDisplayPath, langSaveTarget, langStrLanguageType } from "./langModel";
import { loadSettings, updateSettings } from "./model";
import { useToolsDialog } from "./toolsStore";
import styles from "./Tools.module.css";

function sourceKey(source: LangSource): string {
  return `${source.kind}|${source.jar ?? ""}|${source.file ?? ""}|${source.entryName ?? ""}|${source.relativePath}`;
}

function highlightLine(line: string, keyword: string): ReactNode {
  if (!keyword) return line;
  const index = line.indexOf(keyword);
  if (index < 0) return line;
  return (
    <>
      {line.slice(0, index)}
      <span className={styles.hitMark}>{keyword}</span>
      {line.slice(index + keyword.length)}
    </>
  );
}

export function MultiLangFinderDialog() {
  const close = useToolsDialog((s) => s.close);
  const [settings] = useState(loadSettings);
  const [home, setHome] = useState(settings.nccHome);
  const [summary, setSummary] = useState<LangIndexSummary | null>(null);
  const [indexing, setIndexing] = useState(false);
  const [searchType, setSearchType] = useState<LangSearchType>("all");
  const [keyword, setKeyword] = useState("");
  const [searching, setSearching] = useState(false);
  const [matches, setMatches] = useState<LangMatch[] | null>(null);
  const [status, setStatus] = useState(tx("Ready"));
  const [progressText, setProgressText] = useState(tx("Ready"));
  const [editing, setEditing] = useState<LangSource | null>(null);
  const requestRef = useRef<number | null>(null);

  useEffect(() => {
    let live = true;
    const start = useProject.getState().project?.root ?? null;
    void call(commands.patchLangLocateHome(start))
      .then((found) => {
        if (live && found) setHome(found);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  async function browseHome() {
    const picked = await openFileDialog({
      directory: true,
      title: tx("Select NCC Home root"),
      defaultPath: home || undefined,
    });
    if (typeof picked === "string") setHome(ipcPath(picked));
  }

  async function buildIndex() {
    if (indexing) return;
    const trimmed = home.trim();
    if (!trimmed) {
      await showError(tx("Multi-language Finder"), tx("Choose the NCC Home root directory."));
      return;
    }
    setIndexing(true);
    setProgressText(tx("Building index..."));
    setStatus(tx("Building the multi-language index..."));
    const requestId = nextRequestId();
    requestRef.current = requestId;
    const channel = new Channel<string>();
    channel.onmessage = (line) => setProgressText(line);
    try {
      const next = await call(commands.patchLangIndex(requestId, trimmed, channel));
      requestRef.current = null;
      setSummary(next);
      setProgressText(tx("Ready"));
      if (next.warnings.length > 0) setStatus(`⚠ ${next.warnings[next.warnings.length - 1]}`);
      else setStatus(formatMessage(tx("Index built: {count} multi-language files"), { count: next.sourceCount }));
      updateSettings({ nccHome: trimmed });
      setIndexing(false);
      if (keyword.trim()) void doSearch(next);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setIndexing(false);
      requestRef.current = null;
      setProgressText(tx("Failed"));
      setStatus(`✗ ${tx("Failed to build the index")}: ${message}`);
      await showError(tx("Failed to Build Multi-language Index"), message);
    }
  }

  async function doSearch(override?: LangIndexSummary) {
    const index = override ?? summary;
    if (!index) {
      await showError(tx("Multi-language Finder"), tx("Build the index first."));
      return;
    }
    const kw = keyword.trim();
    if (!kw) return;
    setSearching(true);
    setProgressText(tx("Searching..."));
    setStatus(tx("Searching..."));
    const channel = new Channel<string>();
    channel.onmessage = () => undefined;
    try {
      const result = await call(commands.patchLangSearch(home.trim(), kw, searchType, channel));
      setMatches(result);
      const hitCount = result.reduce((count, match) => count + match.hits.length, 0);
      setStatus(formatMessage(tx("Found {files} files, {hits} records"), { files: result.length, hits: hitCount }));
      setProgressText(tx("Ready"));
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setProgressText(tx("Failed"));
      setStatus(`✗ ${tx("Search failed")}: ${message}`);
    } finally {
      setSearching(false);
    }
  }

  function handleClose() {
    if (requestRef.current != null) void commands.cancelRequest(requestRef.current);
    close();
  }

  const infoText = useMemo(() => {
    if (!summary) return tx("No index built");
    let text = formatMessage(tx("Searchable multi-language files: {count}"), { count: summary.sourceCount });
    if (summary.languages.length > 0) {
      text += `; ${tx("Installed languages")}: ${summary.languages.map((language) => `【${language}】`).join("")}`;
    }
    return text;
  }, [summary]);

  const hitCount = matches ? matches.reduce((count, match) => count + match.hits.length, 0) : 0;

  return (
    <>
      <Dialog
        open
        modeless
        title={tx("Multi-language Finder")}
        onClose={handleClose}
        width={1000}
        maxHeight={820}
        buttons={[{ label: tx("Close"), role: "cancel", onClick: handleClose }]}
      >
        <div className={styles.body}>
          <div className={styles.section}>
            <div className={styles.sectionTitle}>
              <T>Configuration</T>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>NCC Home root</T>
              </span>
              <div className={styles.grow2}>
                <Input value={home} mono onChange={(e) => setHome(e.target.value)} />
              </div>
              <Button variant="secondary" onClick={() => void browseHome()}>
                <T>Browse…</T>
              </Button>
              <Button variant="secondary" disabled={indexing} onClick={() => void buildIndex()}>
                <T>Build Index</T>
              </Button>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Index info</T>
              </span>
              <span className={`${styles.status} ${summary ? styles.ok : ""}`}>{infoText}</span>
            </div>
          </div>

          <div className={styles.section}>
            <div className={styles.sectionTitle}>
              <T>Search</T>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Scope</T>
              </span>
              <Select
                value={searchType}
                options={[
                  { value: "all", label: tx("All") },
                  { value: "back", label: tx("Backend") },
                  { value: "front", label: tx("Front-end") },
                ]}
                onChange={setSearchType}
                aria-label={tx("Scope")}
              />
              <span className={styles.labelSmall}>
                <T>Keyword</T>
              </span>
              <div className={styles.grow2}>
                <Input
                  value={keyword}
                  onChange={(e) => setKeyword(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void doSearch();
                    }
                  }}
                />
              </div>
              <Button variant="secondary" disabled={searching} onClick={() => void doSearch()}>
                <T>Find</T>
              </Button>
            </div>
          </div>

          <div className={styles.results}>
            {matches && matches.length > 0 ? (
              matches.map((match) => {
                const source = match.source;
                const language = langStrLanguageType(source);
                const badgeClass =
                  source.kind === "patch"
                    ? styles.badgePatch
                    : source.kind === "front"
                      ? styles.badgeFront
                      : styles.badge;
                const badge =
                  source.kind === "patch" ? tx("[patch]") : source.kind === "front" ? tx("[front-end]") : "[jar]";
                return (
                  <div key={sourceKey(source)}>
                    <div
                      className={styles.fileRow}
                      title={langDisplayPath(source)}
                      onDoubleClick={() => setEditing(source)}
                    >
                      <span>{langDisplayName(source)}</span>
                      {language ? <span className={styles.badgeLang}>【{language}】</span> : null}
                      <span className={badgeClass}>{badge}</span>
                    </div>
                    {match.hits.map((hit: LangHit) => (
                      <div
                        key={`${hit.lineNum}:${hit.line}`}
                        className={styles.hitRow}
                        title={hit.line}
                        onDoubleClick={() => setEditing(source)}
                      >
                        {`Line ${hit.lineNum + 1} : `}
                        {highlightLine(hit.line, keyword.trim())}
                      </div>
                    ))}
                  </div>
                );
              })
            ) : (
              <span className={styles.hint}>
                {matches ? tx("No matching records") : tx("Double-click a result to edit it")}
              </span>
            )}
          </div>

          <div className={styles.row}>
            <span className={styles.status}>{status}</span>
            <span className={styles.grow} />
            <span className={styles.indeterminate}>
              {indexing || searching ? <Spinner size={12} /> : null}
              <span>{progressText}</span>
            </span>
            {matches ? (
              <span className={styles.status}>
                {formatMessage(tx("{files} files / {hits} records"), { files: matches.length, hits: hitCount })}
              </span>
            ) : null}
          </div>
        </div>
      </Dialog>
      {editing && (
        <MultiLangEditDialog
          home={home.trim()}
          source={editing}
          onClose={(modified) => {
            setEditing(null);
            if (modified && keyword.trim()) void doSearch();
          }}
        />
      )}
    </>
  );
}

function MultiLangEditDialog({
  home,
  source,
  onClose,
}: {
  home: string;
  source: LangSource;
  onClose: (modified: boolean) => void;
}) {
  const [content, setContent] = useState("");
  const [original, setOriginal] = useState("");
  const [status, setStatus] = useState(tx("Loading..."));
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    let live = true;
    void call(commands.patchLangRead(source))
      .then((read) => {
        if (!live) return;
        setContent(read.content);
        setOriginal(read.content);
        const lines = read.content.split(/\r\n|\r|\n/).length;
        const bom = read.hadBom ? tx(" (with BOM)") : "";
        setStatus(
          formatMessage(tx("Encoding {encoding}{bom}  {lines} lines"), {
            encoding: read.encoding,
            bom,
            lines,
          }),
        );
      })
      .catch((e: unknown) => {
        if (!live) return;
        const message = e instanceof Error ? e.message : String(e);
        setStatus(`✗ ${tx("Read failed")}: ${message}`);
        void showError(tx("Failed to Read Multi-language File"), message);
      });
    return () => {
      live = false;
    };
  }, [source]);

  async function save(target?: string) {
    if (saving) return;
    const defaultTarget = langSaveTarget(source, home);
    const targetPath = target ?? defaultTarget;
    const kind = await call(commands.fsEntryKind(ipcPath(targetPath))).catch(() => null);
    if (kind === "file") {
      const ok = await confirm({
        title: target === undefined ? tx("Save Multi-language File") : tx("Save Multi-language File As"),
        message: formatMessage(tx("The target file exists and will be backed up before saving:\n{path}\n\nContinue?"), {
          path: targetPath,
        }),
        ok: tx("Continue"),
      });
      if (!ok) return;
    }
    setSaving(true);
    try {
      const result = await call(commands.patchLangSave(home, source, content, target ?? null));
      setOriginal(content);
      setSaved(true);
      const prefix = target === undefined ? tx("Saved to") : tx("Saved as");
      setStatus(`${result.warning ? `${result.warning} | ` : ""}${prefix} ${result.target}`);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setStatus(`✗ ${tx("Save failed")}: ${message}`);
      await showError(tx("Failed to Save Multi-language File"), message);
    } finally {
      setSaving(false);
    }
  }

  async function saveAs() {
    const defaultTarget = langSaveTarget(source, home);
    const picked = await saveFileDialog({
      title: tx("Save As"),
      defaultPath: ipcPath(defaultTarget),
    }).catch(() => null);
    if (typeof picked !== "string" || !picked) return;
    await save(ipcPath(picked));
  }

  async function copyPath() {
    const path = langDisplayPath(source);
    await writeClipboardText(path).catch(() => undefined);
    setStatus(formatMessage(tx("Copied path: {path}"), { path }));
  }

  const modified = saved || content !== original;

  return (
    <Dialog
      open
      modeless
      title={`${tx("Multi-language Edit")} - ${langDisplayName(source)}`}
      onClose={() => onClose(modified)}
      width={920}
      maxHeight={800}
      buttons={[{ label: tx("Close"), role: "cancel", onClick: () => onClose(modified) }]}
    >
      <div className={styles.body}>
        <textarea
          className={styles.editor}
          value={content}
          spellCheck={false}
          aria-label={tx("Multi-language content")}
          onChange={(e) => setContent(e.target.value)}
        />
        <div className={styles.row}>
          <span className={styles.status}>{status}</span>
          <span className={styles.grow} />
          <Button variant="primary" disabled={saving} onClick={() => void save()}>
            {source.kind === "jar" ? tx("Create HOME Patch") : tx("Save")}
          </Button>
          <Button variant="secondary" disabled={saving} onClick={() => void saveAs()}>
            {tx("Save As…")}
          </Button>
          <Button variant="secondary" onClick={() => void copyPath()}>
            {tx("Copy Path")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

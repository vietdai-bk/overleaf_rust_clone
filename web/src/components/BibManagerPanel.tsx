import { useMemo, useState } from 'react';
import { BookMarked, Download, Plus, Search, X } from 'lucide-react';
import { fetchBibFromDoi, formatBibTexEntry, parseBibTex } from '../utils/bibtex';

interface BibManagerPanelProps {
  open: boolean;
  fileCache: Record<string, string>;
  canEdit: boolean;
  onClose: () => void;
  onInsertCite: (key: string) => void;
  onAppendBib: (targetPath: string, bibtexBlock: string) => Promise<void>;
  onToast: (msg: string, isError?: boolean) => void;
}

export function BibManagerPanel({
  open,
  fileCache,
  canEdit,
  onClose,
  onInsertCite,
  onAppendBib,
  onToast,
}: BibManagerPanelProps) {
  const [search, setSearch] = useState('');
  const [doi, setDoi] = useState('');
  const [importing, setImporting] = useState(false);
  const [showAdd, setShowAdd] = useState(false);

  const [entryType, setEntryType] = useState('article');
  const [key, setKey] = useState('');
  const [title, setTitle] = useState('');
  const [author, setAuthor] = useState('');
  const [year, setYear] = useState('');
  const [venue, setVenue] = useState('');

  const bibFiles = useMemo(
    () => Object.keys(fileCache).filter((p) => p.endsWith('.bib')).sort(),
    [fileCache],
  );
  const defaultBibPath = bibFiles[0] ?? 'references.bib';

  const entries = useMemo(() => {
    const all = bibFiles.flatMap((path) => parseBibTex(fileCache[path] ?? '', path));
    const q = search.trim().toLowerCase();
    if (!q) return all;
    return all.filter(
      (e) =>
        e.key.toLowerCase().includes(q) ||
        e.title.toLowerCase().includes(q) ||
        e.author.toLowerCase().includes(q) ||
        e.year.includes(q),
    );
  }, [bibFiles, fileCache, search]);

  if (!open) return null;

  const handleImportDoi = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!doi.trim()) return;
    setImporting(true);
    try {
      const { entry, bibtex } = await fetchBibFromDoi(doi);
      await onAppendBib(defaultBibPath, bibtex);
      setDoi('');
      onToast(`Imported ${entry.key} into ${defaultBibPath}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'DOI import failed', true);
    } finally {
      setImporting(false);
    }
  };

  const handleAddManual = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!key.trim() || !title.trim()) return;
    const block = formatBibTexEntry({
      type: entryType,
      key: key.trim(),
      title: title.trim(),
      author: author.trim(),
      year: year.trim(),
      venue: venue.trim(),
    });
    await onAppendBib(defaultBibPath, block);
    setKey('');
    setTitle('');
    setAuthor('');
    setYear('');
    setVenue('');
    setShowAdd(false);
    onToast(`Added ${key.trim()} to ${defaultBibPath}`);
  };

  return (
    <aside className="comments-panel">
      <div className="sidebar-section-header">
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
          <BookMarked size={13} />
          References
        </span>
        <div className="sidebar-actions">
          {canEdit && (
            <button
              className="btn-icon"
              title="Add BibTeX entry"
              aria-label="Add BibTeX entry"
              onClick={() => setShowAdd((v) => !v)}
            >
              <Plus size={14} />
            </button>
          )}
          <button className="btn-icon" aria-label="Close references" onClick={onClose}>
            <X size={14} />
          </button>
        </div>
      </div>

      <div className="bib-controls">
        <div className="bib-search-wrap">
          <Search size={12} style={{ color: 'var(--ink-muted)', flexShrink: 0 }} />
          <input
            className="bib-search-input"
            placeholder="Filter by key, author, title..."
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>

        {canEdit && (
          <form className="bib-doi-form" onSubmit={handleImportDoi}>
            <input
              className="field-input"
              style={{ height: 26, fontSize: 11.5, flex: 1, minWidth: 0 }}
              placeholder="Import DOI (10.xxxx/...)"
              value={doi}
              onChange={(e) => setDoi(e.target.value)}
            />
            <button
              type="submit"
              className="btn btn-subtle"
              style={{ height: 26, fontSize: 11.5, padding: '0 8px' }}
              disabled={importing || !doi.trim()}
            >
              <Download size={11} />
              <span>{importing ? '...' : 'Fetch'}</span>
            </button>
          </form>
        )}
      </div>

      <div className="comments-scroll">
        {showAdd && canEdit && (
          <form className="comment-card draft" onSubmit={handleAddManual}>
            <div style={{ display: 'flex', gap: 6 }}>
              <select
                className="engine-select"
                style={{ height: 26, fontSize: 11.5 }}
                value={entryType}
                onChange={(e) => setEntryType(e.target.value)}
              >
                <option value="article">article</option>
                <option value="inproceedings">inproceedings</option>
                <option value="book">book</option>
                <option value="misc">misc</option>
              </select>
              <input
                className="field-input"
                style={{ height: 26, fontSize: 11.5, flex: 1, minWidth: 0 }}
                placeholder="citekey"
                value={key}
                onChange={(e) => setKey(e.target.value)}
                required
              />
            </div>
            <input
              className="field-input"
              style={{ height: 26, fontSize: 11.5 }}
              placeholder="Title"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required
            />
            <input
              className="field-input"
              style={{ height: 26, fontSize: 11.5 }}
              placeholder="Authors (A. One and B. Two)"
              value={author}
              onChange={(e) => setAuthor(e.target.value)}
            />
            <div style={{ display: 'flex', gap: 6 }}>
              <input
                className="field-input"
                style={{ height: 26, fontSize: 11.5, width: 70 }}
                placeholder="Year"
                value={year}
                onChange={(e) => setYear(e.target.value)}
              />
              <input
                className="field-input"
                style={{ height: 26, fontSize: 11.5, flex: 1, minWidth: 0 }}
                placeholder="Journal / Publisher"
                value={venue}
                onChange={(e) => setVenue(e.target.value)}
              />
            </div>
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
              <button
                type="button"
                className="btn btn-ghost"
                style={{ height: 24, fontSize: 11.5 }}
                onClick={() => setShowAdd(false)}
              >
                Cancel
              </button>
              <button
                type="submit"
                className="btn btn-primary"
                style={{ height: 24, fontSize: 11.5 }}
              >
                Add
              </button>
            </div>
          </form>
        )}

        {entries.map((entry) => (
          <div key={`${entry.filePath}:${entry.key}`} className="bib-card">
            <div className="bib-card-top">
              <code className="bib-key">{entry.key}</code>
              <button
                className="btn btn-subtle"
                style={{ height: 22, fontSize: 11, padding: '0 7px' }}
                onClick={() => onInsertCite(entry.key)}
                title={`Insert \\cite{${entry.key}}`}
              >
                Cite
              </button>
            </div>
            <div className="bib-title">{entry.title}</div>
            {(entry.author || entry.year || entry.venue) && (
              <div className="bib-meta">
                {[entry.author, entry.year, entry.venue].filter(Boolean).join(' · ')}
              </div>
            )}
          </div>
        ))}

        {entries.length === 0 && (
          <div className="empty-state-inline" style={{ padding: 14 }}>
            {bibFiles.length === 0
              ? 'No .bib file yet. Import a DOI or add an entry to create references.bib.'
              : 'No matching BibTeX entries.'}
          </div>
        )}
      </div>
    </aside>
  );
}

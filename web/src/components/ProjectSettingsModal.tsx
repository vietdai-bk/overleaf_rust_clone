import { useEffect, useState } from 'react';
import { FolderOpen, RefreshCw, RotateCcw, Settings, X } from 'lucide-react';
import { api } from '../api/client';
import type { CompilerEngine, FileEntry, HealthInfo, Project } from '../api/types';

interface ProjectSettingsModalProps {
  open: boolean;
  project: Project | null;
  files: FileEntry[];
  health: HealthInfo | null;
  canEdit: boolean;
  compiling: boolean;
  onClose: () => void;
  onSave: (updates: {
    name: string;
    main_file: string;
    compiler: CompilerEngine;
    source_dir?: string;
    copy_files?: boolean;
  }) => Promise<void>;
  onCleanRecompile: () => Promise<void>;
}

export function ProjectSettingsModal({
  open,
  project,
  files,
  health,
  canEdit,
  compiling,
  onClose,
  onSave,
  onCleanRecompile,
}: ProjectSettingsModalProps) {
  const [name, setName] = useState('');
  const [mainFile, setMainFile] = useState('main.tex');
  const [compiler, setCompiler] = useState<CompilerEngine>('pdflatex');
  const [sourceDir, setSourceDir] = useState('');
  const [copyFiles, setCopyFiles] = useState(true);
  const [pickingFolder, setPickingFolder] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open || !project) return;
    setName(project.name);
    setMainFile(project.main_file);
    setCompiler(project.compiler);
    setSourceDir(project.source_dir ?? '');
    setCopyFiles(true);
    setFormError(null);
  }, [open, project]);

  if (!open || !project) return null;

  const texFiles = files.filter((f) => !f.is_dir && f.name.endsWith('.tex')).map((f) => f.path);
  const originalSourceDir = project.source_dir ?? '';
  const sourceDirChanged = sourceDir.trim() !== originalSourceDir.trim();
  const defaultSrcPlaceholder = health?.default_data_dir
    ? `${health.default_data_dir}/projects/${project.id}/src`
    : 'Default FerroTeX storage';

  const handleBrowse = async () => {
    setFormError(null);
    setPickingFolder(true);
    try {
      const res = await api.pickLocalFolder(sourceDir.trim() || undefined);
      if (res.path) {
        setSourceDir(res.path);
      }
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Failed to open folder picker');
    } finally {
      setPickingFolder(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) return;
    setFormError(null);
    setSaving(true);
    try {
      const payload: {
        name: string;
        main_file: string;
        compiler: CompilerEngine;
        source_dir?: string;
        copy_files?: boolean;
      } = { name: name.trim(), main_file: mainFile, compiler };
      if (health?.local_fs_enabled && sourceDirChanged) {
        payload.source_dir = sourceDir.trim();
        payload.copy_files = copyFiles;
      }
      await onSave(payload);
      onClose();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Failed to save settings');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(480px, 100%)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Settings size={16} />
            <h2>Project Settings</h2>
          </div>
          <button className="btn-icon" aria-label="Close" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          <form className="create-form" onSubmit={handleSubmit}>
            <label className="settings-label">
              <span>Project name</span>
              <input
                className="field-input"
                value={name}
                disabled={!canEdit}
                onChange={(e) => setName(e.target.value)}
                required
              />
            </label>

            <label className="settings-label">
              <span>Main document</span>
              <select
                className="field-input"
                value={mainFile}
                disabled={!canEdit}
                onChange={(e) => setMainFile(e.target.value)}
              >
                {texFiles.includes(mainFile) ? null : (
                  <option value={mainFile}>{mainFile}</option>
                )}
                {texFiles.map((f) => (
                  <option key={f} value={f}>
                    {f}
                  </option>
                ))}
              </select>
            </label>

            <label className="settings-label">
              <span>Compiler engine</span>
              <select
                className="field-input"
                value={compiler}
                disabled={!canEdit}
                onChange={(e) => setCompiler(e.target.value as CompilerEngine)}
              >
                <option value="pdflatex">pdfLaTeX</option>
                <option value="xelatex">XeLaTeX</option>
                <option value="lualatex">LuaLaTeX</option>
                <option value="tectonic">Tectonic (Portable)</option>
              </select>
            </label>

            {health?.local_fs_enabled && (
              <div className="settings-label" style={{ gap: 5 }}>
                <span>Source code folder</span>
                <div style={{ display: 'flex', gap: 6 }}>
                  <input
                    className="field-input"
                    style={{ flex: 1, fontFamily: 'var(--font-mono)', fontSize: 12 }}
                    placeholder={defaultSrcPlaceholder}
                    disabled={!canEdit}
                    value={sourceDir}
                    onChange={(e) => setSourceDir(e.target.value)}
                  />
                  {canEdit && (
                    <button
                      type="button"
                      className="btn btn-subtle"
                      disabled={pickingFolder}
                      onClick={() => void handleBrowse()}
                    >
                      <FolderOpen size={13} />
                      <span>{pickingFolder ? '...' : 'Browse...'}</span>
                    </button>
                  )}
                  {canEdit && sourceDir.trim() !== '' && (
                    <button
                      type="button"
                      className="btn btn-subtle"
                      title="Reset to default storage"
                      onClick={() => setSourceDir('')}
                    >
                      <RotateCcw size={13} />
                    </button>
                  )}
                </div>
                {sourceDirChanged && canEdit && (
                  <label
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      gap: 6,
                      fontSize: 12,
                      color: 'var(--ink-muted)',
                      cursor: 'pointer',
                    }}
                  >
                    <input
                      type="checkbox"
                      checked={copyFiles}
                      onChange={(e) => setCopyFiles(e.target.checked)}
                    />
                    <span>Copy current files into the new folder (won&apos;t overwrite existing)</span>
                  </label>
                )}
              </div>
            )}

            {formError && (
              <div style={{ fontSize: 12, color: 'var(--danger, #c62828)' }}>{formError}</div>
            )}

            {canEdit && (
              <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 6 }}>
                <button
                  type="button"
                  className="btn btn-subtle"
                  disabled={compiling}
                  onClick={async () => {
                    onClose();
                    await onCleanRecompile();
                  }}
                >
                  <RefreshCw size={13} />
                  <span>Clean &amp; recompile</span>
                </button>
                <button type="submit" className="btn btn-primary" disabled={saving || !name.trim()}>
                  <span>{saving ? 'Saving...' : 'Save changes'}</span>
                </button>
              </div>
            )}
          </form>

          {health && (
            <section>
              <h3 className="modal-section-title">Compiler backend &amp; toolchain</h3>
              <div className="toolchain-grid">
                <div className="toolchain-item">
                  <span>Backend</span>
                  <span className="tree-badge">{health.compiler_backend}</span>
                </div>
                {(
                  [
                    'pdflatex',
                    'xelatex',
                    'lualatex',
                    'latexmk',
                    'synctex',
                    'tectonic',
                    'docker',
                  ] as const
                ).map(
                  (key) => (
                    <div key={key} className="toolchain-item">
                      <span>{key}</span>
                      <span
                        className={`toolchain-status ${health.toolchain[key] ? 'ok' : 'missing'}`}
                      >
                        {health.toolchain[key] ? 'ready' : 'missing'}
                      </span>
                    </div>
                  ),
                )}
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}

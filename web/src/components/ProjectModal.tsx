import { useState } from 'react';
import { FolderOpen, FolderPlus, Trash2, X } from 'lucide-react';
import { api } from '../api/client';
import type { CompilerEngine, Project, TemplateInfo } from '../api/types';

interface ProjectModalProps {
  open: boolean;
  projects: Project[];
  activeProjectId: string | null;
  templates: TemplateInfo[];
  canCreate: boolean;
  localFsEnabled?: boolean;
  defaultDataDir?: string;
  onClose: () => void;
  onSelectProject: (project: Project) => void;
  onCreateProject: (
    name: string,
    template: string,
    compiler?: CompilerEngine,
    sourceDir?: string,
  ) => Promise<void>;
  onDeleteProject: (project: Project) => Promise<void>;
}

export function ProjectModal({
  open,
  projects,
  activeProjectId,
  templates,
  canCreate,
  localFsEnabled = false,
  defaultDataDir,
  onClose,
  onSelectProject,
  onCreateProject,
  onDeleteProject,
}: ProjectModalProps) {
  const [name, setName] = useState('');
  const [template, setTemplate] = useState('paper');
  const [sourceDir, setSourceDir] = useState('');
  const [pickingFolder, setPickingFolder] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  if (!open) return null;

  const selectedTemplate = templates.find((t) => t.id === template);

  const handleBrowse = async () => {
    setFormError(null);
    setPickingFolder(true);
    try {
      const res = await api.pickLocalFolder(sourceDir.trim() || undefined);
      if (res.path) {
        setSourceDir(res.path);
        if (!name.trim()) {
          const parts = res.path.split(/[\\/]+/).filter(Boolean);
          if (parts.length > 0) setName(parts[parts.length - 1]);
        }
      }
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Failed to open folder picker');
    } finally {
      setPickingFolder(false);
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return;
    setFormError(null);
    setSubmitting(true);
    try {
      await onCreateProject(
        trimmed,
        template,
        selectedTemplate?.default_compiler,
        sourceDir.trim() || undefined,
      );
      setName('');
      setSourceDir('');
      onClose();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Failed to create project');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>Projects</h2>
          <button className="btn-icon" aria-label="Close modal" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          <section>
            <h3 className="modal-section-title">Open a project</h3>
            <div className="project-list">
              {projects.map((p) => (
                <div
                  key={p.id}
                  className={`project-row ${p.id === activeProjectId ? 'active' : ''}`}
                >
                  <div
                    className="project-row-meta"
                    onClick={() => {
                      onSelectProject(p);
                      onClose();
                    }}
                  >
                    <div className="project-row-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                      <span>{p.name}</span>
                      {p.role && p.role !== 'owner' && (
                        <span className="tree-badge">
                          {p.role === 'editor' ? 'Can edit' : 'View only'}
                        </span>
                      )}
                    </div>
                    <div className="project-row-sub">
                      {p.compiler} · main: {p.main_file}
                    </div>
                    {p.source_dir && (
                      <div
                        className="project-row-sub"
                        title={p.source_dir}
                        style={{
                          fontFamily: 'var(--font-mono)',
                          fontSize: 11,
                          opacity: 0.78,
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                      >
                        {p.source_dir}
                      </div>
                    )}
                  </div>
                  {projects.length > 1 && (p.role ?? 'owner') === 'owner' && (
                    <button
                      className="btn-icon"
                      title="Delete project"
                      aria-label="Delete project"
                      onClick={() => {
                        const msg = p.source_dir
                          ? `Remove project "${p.name}" from FerroTeX?\n\nYour files in ${p.source_dir} will NOT be deleted.`
                          : `Delete project "${p.name}" and all its files?`;
                        if (window.confirm(msg)) {
                          void onDeleteProject(p);
                        }
                      }}
                    >
                      <Trash2 size={14} />
                    </button>
                  )}
                </div>
              ))}
            </div>
          </section>

          {canCreate && (
            <section>
              <h3 className="modal-section-title">Create new project</h3>
              <form className="create-form" onSubmit={handleCreate}>
                <input
                  className="field-input"
                  placeholder="Project name (e.g. Thesis Draft)"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />

                {localFsEnabled && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                    <label
                      style={{
                        fontSize: 12,
                        color: 'var(--ink-muted)',
                        fontWeight: 500,
                      }}
                    >
                      Source code folder (optional)
                    </label>
                    <div style={{ display: 'flex', gap: 6 }}>
                      <input
                        className="field-input"
                        style={{ flex: 1, fontFamily: 'var(--font-mono)', fontSize: 12 }}
                        placeholder="Default storage or choose a local folder..."
                        value={sourceDir}
                        onChange={(e) => setSourceDir(e.target.value)}
                      />
                      <button
                        type="button"
                        className="btn btn-subtle"
                        disabled={pickingFolder}
                        onClick={() => void handleBrowse()}
                      >
                        <FolderOpen size={13} />
                        <span>{pickingFolder ? 'Opening...' : 'Browse...'}</span>
                      </button>
                    </div>
                    <div style={{ fontSize: 11, color: 'var(--ink-muted)', lineHeight: 1.35 }}>
                      Existing .tex files in the chosen folder will NOT be overwritten.
                      {defaultDataDir ? ` Leave empty to use ${defaultDataDir}.` : ''}
                    </div>
                  </div>
                )}

                {formError && (
                  <div style={{ fontSize: 12, color: 'var(--danger, #c62828)' }}>{formError}</div>
                )}

                <div className="template-grid">
                  {templates.map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      className={`template-option ${template === t.id ? 'selected' : ''}`}
                      onClick={() => setTemplate(t.id)}
                    >
                      <div className="template-name">{t.name}</div>
                      <div className="template-desc">{t.description}</div>
                    </button>
                  ))}
                </div>

                <div style={{ display: 'flex', justifyContent: 'flex-end', marginTop: 4 }}>
                  <button
                    type="submit"
                    className="btn btn-primary"
                    disabled={!name.trim() || submitting}
                  >
                    <FolderPlus size={14} />
                    <span>{submitting ? 'Creating...' : 'Create project'}</span>
                  </button>
                </div>
              </form>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}

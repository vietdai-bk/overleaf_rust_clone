import { useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  File,
  FileCode2,
  FilePlus2,
  Folder,
  FolderOpen,
  FolderPlus,
  Image as ImageIcon,
  Pencil,
  Star,
  Trash2,
  Upload,
} from 'lucide-react';
import type { FileEntry } from '../api/types';

interface FileTreeProps {
  files: FileEntry[];
  activePath: string | null;
  mainFile: string;
  canEdit: boolean;
  onSelectFile: (entry: FileEntry) => void;
  onCreateFile: (relPath: string) => Promise<void>;
  onCreateFolder: (relPath: string) => Promise<void>;
  onRename: (from: string, to: string) => Promise<void>;
  onDelete: (path: string) => Promise<void>;
  onUpload: (files: File[], dir?: string) => Promise<void>;
  onSetMainFile: (path: string) => Promise<void>;
}

function parentDir(path: string): string {
  const idx = path.lastIndexOf('/');
  return idx === -1 ? '' : path.slice(0, idx);
}

function depthOf(path: string): number {
  return path.split('/').length - 1;
}

export function FileTree({
  files,
  activePath,
  mainFile,
  canEdit,
  onSelectFile,
  onCreateFile,
  onCreateFolder,
  onRename,
  onDelete,
  onUpload,
  onSetMainFile,
}: FileTreeProps) {
  const [collapsedDirs, setCollapsedDirs] = useState<Set<string>>(new Set());
  const [creating, setCreating] = useState<'file' | 'folder' | null>(null);
  const [createValue, setCreateValue] = useState('');
  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState('');
  const [dragOver, setDragOver] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const toggleDir = (path: string) => {
    setCollapsedDirs((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const isHiddenByCollapse = (path: string): boolean => {
    let dir = parentDir(path);
    while (dir) {
      if (collapsedDirs.has(dir)) return true;
      dir = parentDir(dir);
    }
    return false;
  };

  const submitCreate = async () => {
    const trimmed = createValue.trim().replace(/^\/+/, '');
    if (!trimmed || !creating) {
      setCreating(null);
      setCreateValue('');
      return;
    }
    if (creating === 'file') {
      await onCreateFile(trimmed);
    } else {
      await onCreateFolder(trimmed);
    }
    setCreating(null);
    setCreateValue('');
  };

  const submitRename = async () => {
    const trimmed = renameValue.trim();
    if (!renamingPath || !trimmed || trimmed === renamingPath) {
      setRenamingPath(null);
      return;
    }
    await onRename(renamingPath, trimmed);
    setRenamingPath(null);
  };

  const handleDrop = async (e: React.DragEvent) => {
    e.preventDefault();
    setDragOver(false);
    if (!canEdit) return;
    const dropped = Array.from(e.dataTransfer.files);
    if (dropped.length > 0) {
      await onUpload(dropped);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', flex: 1, minHeight: 0 }}>
      <div className="sidebar-section-header">
        <span>Files</span>
        {canEdit && (
          <div className="sidebar-actions">
            <button
              className="btn-icon"
              title="New file"
              aria-label="New file"
              onClick={() => {
                setCreating('file');
                setCreateValue('');
              }}
            >
              <FilePlus2 size={14} />
            </button>
            <button
              className="btn-icon"
              title="New folder"
              aria-label="New folder"
              onClick={() => {
                setCreating('folder');
                setCreateValue('');
              }}
            >
              <FolderPlus size={14} />
            </button>
            <button
              className="btn-icon"
              title="Upload files"
              aria-label="Upload files"
              onClick={() => fileInputRef.current?.click()}
            >
              <Upload size={14} />
            </button>
            <input
              ref={fileInputRef}
              type="file"
              multiple
              hidden
              onChange={async (e) => {
                const list = Array.from(e.target.files ?? []);
                e.target.value = '';
                if (list.length > 0) await onUpload(list);
              }}
            />
          </div>
        )}
      </div>

      <div
        className={`file-tree-scroll ${dragOver && canEdit ? 'drag-over' : ''}`}
        onDragOver={(e) => {
          if (!canEdit) return;
          e.preventDefault();
          setDragOver(true);
        }}
        onDragLeave={() => setDragOver(false)}
        onDrop={handleDrop}
      >
        {creating && (
          <div className="tree-create-row">
            <input
              autoFocus
              className="tree-inline-input"
              style={{ width: '100%' }}
              placeholder={creating === 'file' ? 'sections/new.tex' : 'figures'}
              value={createValue}
              onChange={(e) => setCreateValue(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void submitCreate();
                if (e.key === 'Escape') {
                  setCreating(null);
                  setCreateValue('');
                }
              }}
              onBlur={() => void submitCreate()}
            />
          </div>
        )}

        {files.map((entry) => {
          if (isHiddenByCollapse(entry.path)) return null;
          const depth = depthOf(entry.path);
          const isCollapsed = collapsedDirs.has(entry.path);
          const isSelected = activePath === entry.path;
          const isMain = entry.path === mainFile;
          const isImage = /\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(entry.name);
          const isTex = /\.(tex|bib|sty|cls)$/i.test(entry.name);

          return (
            <div
              key={entry.path}
              className={`tree-row ${isSelected ? 'selected' : ''}`}
              style={{ paddingLeft: 8 + depth * 14 }}
              onClick={() => {
                if (entry.is_dir) toggleDir(entry.path);
                else onSelectFile(entry);
              }}
            >
              {entry.is_dir ? (
                <>
                  {isCollapsed ? (
                    <ChevronRight size={13} style={{ flexShrink: 0, color: 'var(--ink-muted)' }} />
                  ) : (
                    <ChevronDown size={13} style={{ flexShrink: 0, color: 'var(--ink-muted)' }} />
                  )}
                  {isCollapsed ? (
                    <Folder size={14} style={{ flexShrink: 0, color: 'var(--ink-muted)' }} />
                  ) : (
                    <FolderOpen size={14} style={{ flexShrink: 0, color: 'var(--accent-primary)' }} />
                  )}
                </>
              ) : (
                <>
                  <span style={{ width: 13, flexShrink: 0 }} />
                  {isImage ? (
                    <ImageIcon size={14} style={{ flexShrink: 0, color: 'var(--syntax-string)' }} />
                  ) : isTex ? (
                    <FileCode2 size={14} style={{ flexShrink: 0, color: 'var(--syntax-command)' }} />
                  ) : (
                    <File size={14} style={{ flexShrink: 0, color: 'var(--ink-muted)' }} />
                  )}
                </>
              )}

              {renamingPath === entry.path ? (
                <input
                  autoFocus
                  className="tree-inline-input"
                  value={renameValue}
                  onClick={(e) => e.stopPropagation()}
                  onChange={(e) => setRenameValue(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void submitRename();
                    if (e.key === 'Escape') setRenamingPath(null);
                  }}
                  onBlur={() => void submitRename()}
                />
              ) : (
                <>
                  <span className="tree-name" title={entry.path}>
                    {entry.name}
                  </span>
                  {isMain && <span className="tree-badge">main</span>}
                  {canEdit && (
                    <div className="tree-row-actions" onClick={(e) => e.stopPropagation()}>
                      {!entry.is_dir && entry.name.endsWith('.tex') && !isMain && (
                        <button
                          className="btn-icon"
                          style={{ width: 20, height: 20 }}
                          title="Set as main file"
                          aria-label="Set as main file"
                          onClick={() => void onSetMainFile(entry.path)}
                        >
                          <Star size={12} />
                        </button>
                      )}
                      <button
                        className="btn-icon"
                        style={{ width: 20, height: 20 }}
                        title="Rename"
                        aria-label="Rename"
                        onClick={() => {
                          setRenamingPath(entry.path);
                          setRenameValue(entry.path);
                        }}
                      >
                        <Pencil size={12} />
                      </button>
                      <button
                        className="btn-icon"
                        style={{ width: 20, height: 20 }}
                        title="Delete"
                        aria-label="Delete"
                        onClick={() => {
                          if (window.confirm(`Delete "${entry.path}"?`)) {
                            void onDelete(entry.path);
                          }
                        }}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  )}
                </>
              )}
            </div>
          );
        })}

        {files.length === 0 && (
          <div className="empty-state-inline">
            No files yet. Create a file or drag and drop assets here.
          </div>
        )}
      </div>
    </div>
  );
}

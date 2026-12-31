import { useEffect, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  CornerLeftUp,
  File,
  FileCode2,
  FilePlus2,
  Folder,
  FolderOpen,
  FolderPlus,
  FolderUp,
  Image as ImageIcon,
  Pencil,
  Star,
  Trash2,
  Upload,
} from 'lucide-react';
import type { UploadFileItem } from '../api/client';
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
  onUpload: (files: UploadFileItem[], dir?: string, emptyDirs?: string[]) => Promise<void>;
  onSetMainFile: (path: string) => Promise<void>;
}

const INTERNAL_DRAG_MIME = 'application/x-ferrotex-path';

interface FsEntry {
  isFile: boolean;
  isDirectory: boolean;
  name: string;
}

interface FsFileEntry extends FsEntry {
  isFile: true;
  file: (success: (f: File) => void, error?: (err: unknown) => void) => void;
}

interface FsDirectoryReader {
  readEntries: (success: (entries: FsEntry[]) => void, error?: (err: unknown) => void) => void;
}

interface FsDirectoryEntry extends FsEntry {
  isDirectory: true;
  createReader: () => FsDirectoryReader;
}

interface ContextMenuState {
  x: number;
  y: number;
  entry: FileEntry | null;
}

function parentDir(path: string): string {
  const idx = path.lastIndexOf('/');
  return idx === -1 ? '' : path.slice(0, idx);
}

function baseName(path: string): string {
  const idx = path.lastIndexOf('/');
  return idx === -1 ? path : path.slice(idx + 1);
}

function depthOf(path: string): number {
  return path.split('/').length - 1;
}

function canMoveTo(srcPath: string, targetDir: string): boolean {
  if (!srcPath) return false;
  if (targetDir === '') return parentDir(srcPath) !== '';
  if (srcPath === targetDir) return false;
  if (parentDir(srcPath) === targetDir) return false;
  if (targetDir.startsWith(`${srcPath}/`)) return false;
  return true;
}

function readAllEntries(reader: FsDirectoryReader): Promise<FsEntry[]> {
  return new Promise((resolve, reject) => {
    const all: FsEntry[] = [];
    const readBatch = () => {
      reader.readEntries((batch) => {
        if (batch.length === 0) {
          resolve(all);
        } else {
          all.push(...batch);
          readBatch();
        }
      }, reject);
    };
    readBatch();
  });
}

function readFileFromEntry(entry: FsFileEntry): Promise<File> {
  return new Promise((resolve, reject) => {
    entry.file(resolve, reject);
  });
}

async function traverseEntry(
  entry: FsEntry,
  prefix: string,
  items: UploadFileItem[],
  emptyDirs: string[],
): Promise<void> {
  if (entry.name === '.git') return;
  const relPath = prefix ? `${prefix}/${entry.name}` : entry.name;
  if (entry.isFile) {
    const file = await readFileFromEntry(entry as FsFileEntry);
    items.push({ file, relativePath: relPath });
    return;
  }
  if (entry.isDirectory) {
    const reader = (entry as FsDirectoryEntry).createReader();
    const children = await readAllEntries(reader);
    const visible = children.filter((c) => c.name !== '.git');
    if (visible.length === 0) {
      emptyDirs.push(relPath);
      return;
    }
    for (const child of visible) {
      await traverseEntry(child, relPath, items, emptyDirs);
    }
  }
}

async function extractDroppedItems(
  dataTransfer: DataTransfer,
): Promise<{ items: UploadFileItem[]; emptyDirs: string[] }> {
  const items: UploadFileItem[] = [];
  const emptyDirs: string[] = [];
  const dtItems = Array.from(dataTransfer.items ?? []);
  const entries: FsEntry[] = [];

  for (const dtItem of dtItems) {
    const maybeGet = (dtItem as DataTransferItem & { webkitGetAsEntry?: () => FsEntry | null })
      .webkitGetAsEntry;
    if (typeof maybeGet === 'function') {
      const entry = maybeGet.call(dtItem);
      if (entry) entries.push(entry);
    }
  }

  if (entries.length > 0) {
    for (const entry of entries) {
      await traverseEntry(entry, '', items, emptyDirs);
    }
    return { items, emptyDirs };
  }

  for (const file of Array.from(dataTransfer.files)) {
    const rel = (file as File & { webkitRelativePath?: string }).webkitRelativePath || file.name;
    items.push({ file, relativePath: rel });
  }
  return { items, emptyDirs };
}

function filesToUploadItems(files: File[]): UploadFileItem[] {
  return files
    .map((file) => {
      const rel = (file as File & { webkitRelativePath?: string }).webkitRelativePath || file.name;
      return { file, relativePath: rel };
    })
    .filter((item) => !item.relativePath.split('/').includes('.git'));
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
  const [draggingPath, setDraggingPath] = useState<string | null>(null);
  const [dropTargetDir, setDropTargetDir] = useState<string | null>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const folderInputRef = useRef<HTMLInputElement | null>(null);
  const uploadTargetDirRef = useRef<string | undefined>(undefined);
  const draggedPathRef = useRef<string | null>(null);
  const expandTimerRef = useRef<number | null>(null);
  const expandTimerDirRef = useRef<string | null>(null);
  const scrollContainerRef = useRef<HTMLDivElement | null>(null);

  const setFolderInputNode = (node: HTMLInputElement | null) => {
    folderInputRef.current = node;
    if (node) {
      node.setAttribute('webkitdirectory', '');
      node.setAttribute('directory', '');
    }
  };

  const clearExpandTimer = () => {
    if (expandTimerRef.current !== null) {
      window.clearTimeout(expandTimerRef.current);
      expandTimerRef.current = null;
      expandTimerDirRef.current = null;
    }
  };

  const resetDragState = () => {
    clearExpandTimer();
    draggedPathRef.current = null;
    setDraggingPath(null);
    setDropTargetDir(null);
  };

  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setContextMenu(null);
    };
    window.addEventListener('click', close);
    window.addEventListener('contextmenu', close);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('click', close);
      window.removeEventListener('contextmenu', close);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [contextMenu]);

  useEffect(() => {
    return () => clearExpandTimer();
  }, []);

  const expandDir = (dir: string) => {
    if (!dir) return;
    setCollapsedDirs((prev) => {
      if (!prev.has(dir)) return prev;
      const next = new Set(prev);
      next.delete(dir);
      return next;
    });
  };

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

  const startCreate = (kind: 'file' | 'folder', dir?: string) => {
    if (dir) expandDir(dir);
    setCreating(kind);
    setCreateValue(dir ? `${dir}/` : '');
    if (scrollContainerRef.current) {
      scrollContainerRef.current.scrollTop = 0;
    }
  };

  const triggerUploadFiles = (dir?: string) => {
    uploadTargetDirRef.current = dir || undefined;
    fileInputRef.current?.click();
  };

  const triggerUploadFolder = (dir?: string) => {
    uploadTargetDirRef.current = dir || undefined;
    folderInputRef.current?.click();
  };

  const submitCreate = async () => {
    const trimmed = createValue.trim().replace(/^\/+/, '');
    if (!trimmed || trimmed.endsWith('/') || !creating) {
      setCreating(null);
      setCreateValue('');
      return;
    }
    const parent = parentDir(trimmed);
    if (parent) expandDir(parent);
    if (creating === 'file') {
      await onCreateFile(trimmed);
    } else {
      await onCreateFolder(trimmed);
    }
    setCreating(null);
    setCreateValue('');
  };

  const submitRename = async () => {
    const trimmed = renameValue.trim().replace(/^\/+/, '');
    if (!renamingPath || !trimmed || trimmed === renamingPath) {
      setRenamingPath(null);
      return;
    }
    await onRename(renamingPath, trimmed);
    setRenamingPath(null);
  };

  const scheduleAutoExpand = (dir: string) => {
    if (!dir || !collapsedDirs.has(dir)) {
      clearExpandTimer();
      return;
    }
    if (expandTimerDirRef.current === dir) return;
    clearExpandTimer();
    expandTimerDirRef.current = dir;
    expandTimerRef.current = window.setTimeout(() => {
      expandDir(dir);
      expandTimerRef.current = null;
      expandTimerDirRef.current = null;
    }, 600);
  };

  const isExternalFileDrag = (dt: DataTransfer): boolean =>
    !draggedPathRef.current &&
    Array.from(dt.types ?? []).includes('Files') &&
    !Array.from(dt.types ?? []).includes(INTERNAL_DRAG_MIME);

  const handleDropInto = async (e: React.DragEvent, targetDir: string) => {
    e.preventDefault();
    e.stopPropagation();
    const internalSrc =
      draggedPathRef.current || e.dataTransfer.getData(INTERNAL_DRAG_MIME) || '';
    const dt = e.dataTransfer;
    resetDragState();
    if (!canEdit) return;

    if (internalSrc) {
      if (canMoveTo(internalSrc, targetDir)) {
        const dest = targetDir ? `${targetDir}/${baseName(internalSrc)}` : baseName(internalSrc);
        if (targetDir) expandDir(targetDir);
        await onRename(internalSrc, dest);
      }
      return;
    }

    const { items, emptyDirs } = await extractDroppedItems(dt);
    if (items.length > 0 || emptyDirs.length > 0) {
      if (targetDir) expandDir(targetDir);
      await onUpload(items, targetDir || undefined, emptyDirs);
    }
  };

  const handleRootDragOver = (e: React.DragEvent) => {
    if (!canEdit) return;
    const internalSrc = draggedPathRef.current;
    if (internalSrc) {
      if (!canMoveTo(internalSrc, '')) {
        setDropTargetDir(null);
        return;
      }
      e.preventDefault();
      e.dataTransfer.dropEffect = 'move';
      clearExpandTimer();
      setDropTargetDir('');
      return;
    }
    if (isExternalFileDrag(e.dataTransfer)) {
      e.preventDefault();
      e.dataTransfer.dropEffect = 'copy';
      clearExpandTimer();
      setDropTargetDir('');
    }
  };

  const openContextMenu = (e: React.MouseEvent, entry: FileEntry | null) => {
    if (!canEdit) return;
    e.preventDefault();
    e.stopPropagation();
    const menuWidth = 200;
    const menuHeight = 230;
    const x = Math.min(e.clientX, Math.max(8, window.innerWidth - menuWidth));
    const y = Math.min(e.clientY, Math.max(8, window.innerHeight - menuHeight));
    setContextMenu({ x, y, entry });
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
              onClick={() => startCreate('file')}
            >
              <FilePlus2 size={14} />
            </button>
            <button
              className="btn-icon"
              title="New folder"
              aria-label="New folder"
              onClick={() => startCreate('folder')}
            >
              <FolderPlus size={14} />
            </button>
            <button
              className="btn-icon"
              title="Upload files"
              aria-label="Upload files"
              onClick={() => triggerUploadFiles()}
            >
              <Upload size={14} />
            </button>
            <button
              className="btn-icon"
              title="Upload folder"
              aria-label="Upload folder"
              onClick={() => triggerUploadFolder()}
            >
              <FolderUp size={14} />
            </button>
            <input
              ref={fileInputRef}
              type="file"
              multiple
              hidden
              onChange={async (e) => {
                const list = Array.from(e.target.files ?? []);
                e.target.value = '';
                const dir = uploadTargetDirRef.current;
                uploadTargetDirRef.current = undefined;
                if (list.length > 0) {
                  if (dir) expandDir(dir);
                  await onUpload(filesToUploadItems(list), dir);
                }
              }}
            />
            <input
              ref={setFolderInputNode}
              type="file"
              multiple
              hidden
              onChange={async (e) => {
                const list = Array.from(e.target.files ?? []);
                e.target.value = '';
                const dir = uploadTargetDirRef.current;
                uploadTargetDirRef.current = undefined;
                const items = filesToUploadItems(list);
                if (items.length > 0) {
                  if (dir) expandDir(dir);
                  await onUpload(items, dir);
                }
              }}
            />
          </div>
        )}
      </div>

      <div
        ref={scrollContainerRef}
        className={`file-tree-scroll ${dropTargetDir === '' && canEdit ? 'drag-over' : ''}`}
        onDragOver={handleRootDragOver}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
            setDropTargetDir(null);
            clearExpandTimer();
          }
        }}
        onDrop={(e) => void handleDropInto(e, '')}
        onContextMenu={(e) => openContextMenu(e, null)}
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

        {draggingPath && parentDir(draggingPath) !== '' && (
          <div
            className={`tree-root-drop-hint ${dropTargetDir === '' ? 'active' : ''}`}
            onDragOver={handleRootDragOver}
            onDrop={(e) => void handleDropInto(e, '')}
          >
            <CornerLeftUp size={12} />
            <span>Drop here to move to root</span>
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
          const targetDirForRow = entry.is_dir ? entry.path : parentDir(entry.path);
          const isDragging = draggingPath === entry.path;
          const isDropTarget =
            entry.is_dir
              ? dropTargetDir === entry.path
              : dropTargetDir !== null &&
                dropTargetDir !== '' &&
                dropTargetDir === targetDirForRow;

          return (
            <div
              key={entry.path}
              className={`tree-row ${isSelected ? 'selected' : ''} ${isDragging ? 'dragging' : ''} ${
                isDropTarget ? 'drop-target' : ''
              }`}
              style={{ paddingLeft: 8 + depth * 14 }}
              draggable={canEdit && renamingPath !== entry.path}
              onDragStart={(e) => {
                if (!canEdit || renamingPath === entry.path) return;
                draggedPathRef.current = entry.path;
                setDraggingPath(entry.path);
                e.dataTransfer.setData(INTERNAL_DRAG_MIME, entry.path);
                e.dataTransfer.effectAllowed = 'move';
              }}
              onDragEnd={resetDragState}
              onDragOver={(e) => {
                if (!canEdit) return;
                const internalSrc = draggedPathRef.current;
                if (internalSrc) {
                  if (!canMoveTo(internalSrc, targetDirForRow)) {
                    return;
                  }
                  e.preventDefault();
                  e.stopPropagation();
                  e.dataTransfer.dropEffect = 'move';
                  setDropTargetDir(targetDirForRow);
                  if (entry.is_dir) scheduleAutoExpand(entry.path);
                  else clearExpandTimer();
                  return;
                }
                if (isExternalFileDrag(e.dataTransfer)) {
                  e.preventDefault();
                  e.stopPropagation();
                  e.dataTransfer.dropEffect = 'copy';
                  setDropTargetDir(targetDirForRow);
                  if (entry.is_dir) scheduleAutoExpand(entry.path);
                  else clearExpandTimer();
                }
              }}
              onDrop={(e) => void handleDropInto(e, targetDirForRow)}
              onContextMenu={(e) => openContextMenu(e, entry)}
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
                      {entry.is_dir && (
                        <>
                          <button
                            className="btn-icon"
                            style={{ width: 20, height: 20 }}
                            title="New file in folder"
                            aria-label="New file in folder"
                            onClick={() => startCreate('file', entry.path)}
                          >
                            <FilePlus2 size={12} />
                          </button>
                          <button
                            className="btn-icon"
                            style={{ width: 20, height: 20 }}
                            title="Upload files into folder"
                            aria-label="Upload files into folder"
                            onClick={() => triggerUploadFiles(entry.path)}
                          >
                            <Upload size={12} />
                          </button>
                          <button
                            className="btn-icon"
                            style={{ width: 20, height: 20 }}
                            title="Upload folder into folder"
                            aria-label="Upload folder into folder"
                            onClick={() => triggerUploadFolder(entry.path)}
                          >
                            <FolderUp size={12} />
                          </button>
                        </>
                      )}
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
            No files yet. Create a file or drag and drop files or folders here.
          </div>
        )}
      </div>

      {contextMenu && (
        <div
          className="tree-context-menu"
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onClick={(e) => e.stopPropagation()}
        >
          {contextMenu.entry === null || contextMenu.entry.is_dir ? (
            <>
              <button
                className="tree-context-item"
                onClick={() => {
                  const dir = contextMenu.entry?.path;
                  setContextMenu(null);
                  startCreate('file', dir);
                }}
              >
                <FilePlus2 size={13} />
                <span>{contextMenu.entry ? 'New file here' : 'New file'}</span>
              </button>
              <button
                className="tree-context-item"
                onClick={() => {
                  const dir = contextMenu.entry?.path;
                  setContextMenu(null);
                  startCreate('folder', dir);
                }}
              >
                <FolderPlus size={13} />
                <span>{contextMenu.entry ? 'New folder here' : 'New folder'}</span>
              </button>
              <div className="tree-context-sep" />
              <button
                className="tree-context-item"
                onClick={() => {
                  const dir = contextMenu.entry?.path;
                  setContextMenu(null);
                  triggerUploadFiles(dir);
                }}
              >
                <Upload size={13} />
                <span>{contextMenu.entry ? 'Upload files here' : 'Upload files'}</span>
              </button>
              <button
                className="tree-context-item"
                onClick={() => {
                  const dir = contextMenu.entry?.path;
                  setContextMenu(null);
                  triggerUploadFolder(dir);
                }}
              >
                <FolderUp size={13} />
                <span>{contextMenu.entry ? 'Upload folder here' : 'Upload folder'}</span>
              </button>
              {contextMenu.entry && (
                <>
                  <div className="tree-context-sep" />
                  <button
                    className="tree-context-item"
                    onClick={() => {
                      const target = contextMenu.entry!;
                      setContextMenu(null);
                      setRenamingPath(target.path);
                      setRenameValue(target.path);
                    }}
                  >
                    <Pencil size={13} />
                    <span>Rename</span>
                  </button>
                  <button
                    className="tree-context-item danger"
                    onClick={() => {
                      const target = contextMenu.entry!;
                      setContextMenu(null);
                      if (window.confirm(`Delete "${target.path}"?`)) {
                        void onDelete(target.path);
                      }
                    }}
                  >
                    <Trash2 size={13} />
                    <span>Delete</span>
                  </button>
                </>
              )}
            </>
          ) : (
            <>
              {contextMenu.entry.name.endsWith('.tex') && contextMenu.entry.path !== mainFile && (
                <button
                  className="tree-context-item"
                  onClick={() => {
                    const target = contextMenu.entry!;
                    setContextMenu(null);
                    void onSetMainFile(target.path);
                  }}
                >
                  <Star size={13} />
                  <span>Set as main file</span>
                </button>
              )}
              {parentDir(contextMenu.entry.path) !== '' && (
                <button
                  className="tree-context-item"
                  onClick={() => {
                    const target = contextMenu.entry!;
                    setContextMenu(null);
                    void onRename(target.path, baseName(target.path));
                  }}
                >
                  <CornerLeftUp size={13} />
                  <span>Move to root</span>
                </button>
              )}
              <button
                className="tree-context-item"
                onClick={() => {
                  const target = contextMenu.entry!;
                  setContextMenu(null);
                  setRenamingPath(target.path);
                  setRenameValue(target.path);
                }}
              >
                <Pencil size={13} />
                <span>Rename</span>
              </button>
              <div className="tree-context-sep" />
              <button
                className="tree-context-item danger"
                onClick={() => {
                  const target = contextMenu.entry!;
                  setContextMenu(null);
                  if (window.confirm(`Delete "${target.path}"?`)) {
                    void onDelete(target.path);
                  }
                }}
              >
                <Trash2 size={13} />
                <span>Delete</span>
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
}

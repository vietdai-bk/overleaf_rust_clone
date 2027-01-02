import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import * as Y from 'yjs';
import { yCollab, yUndoManagerKeymap } from 'y-codemirror.next';
import { EditorState, Compartment, StateEffect, StateField } from '@codemirror/state';
import {
  Decoration,
  type DecorationSet,
  EditorView,
  keymap,
  lineNumbers,
  highlightActiveLine,
  highlightActiveLineGutter,
  drawSelection,
} from '@codemirror/view';
import { defaultKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, foldGutter, foldKeymap, indentOnInput } from '@codemirror/language';
import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
} from '@codemirror/autocomplete';
import { highlightSelectionMatches, searchKeymap } from '@codemirror/search';
import { lintGutter, setDiagnostics, type Diagnostic as CmDiagnostic } from '@codemirror/lint';
import {
  Bold,
  Crosshair,
  FileCode2,
  Image as ImageIcon,
  Italic,
  MessageSquarePlus,
  Omega,
  Sigma,
  Table2,
} from 'lucide-react';
import type { Diagnostic } from '../api/types';
import { SymbolPalette } from '../components/SymbolPalette';
import { createLatexCompletionSource, latexLanguageSupport } from './latexLanguage';
import { extractMathAtOffset, MathPreviewBar, type MathContext } from './MathPreviewBar';
import { WebSocketYjsProvider, type CollabStatus, type PeerPresence } from './yjsProvider';

export interface LatexEditorHandle {
  jumpToLine(line: number, column?: number): void;
  jumpToOffset(offset: number): void;
  getCursorPosition(): { line: number; column: number };
  insertSnippet(snippet: string, wrapSelection?: [string, string]): void;
}

interface LatexEditorProps {
  wsUrl: string;
  filePath: string;
  initialContent: string;
  userName: string;
  userColor: string;
  readOnly: boolean;
  diagnostics: Diagnostic[];
  commentedLines: number[];
  pendingJump?: { file: string; line: number; col?: number; seq: number } | null;
  onJumpHandled?: () => void;
  getCompletionIndex: () => { labels: string[]; citations: string[] };
  onContentSnapshot: (content: string, isLocalEdit: boolean) => void;
  onPeersChange: (peers: PeerPresence[]) => void;
  onSaveAndCompile: () => void;
  onCompile: () => void;
  onForwardSyncTex: (line: number, column: number) => void;
  onRequestNewComment: (payload: {
    filePath: string;
    lineStart: number;
    lineEnd: number;
    quote: string;
  }) => void;
}

const wrapCompartment = new Compartment();
const setCommentLinesEffect = StateEffect.define<number[]>();
const commentLineDeco = Decoration.line({ class: 'cm-commented-line' });

const commentedLinesField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(decos, tr) {
    decos = decos.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setCommentLinesEffect)) {
        const uniq = Array.from(new Set(effect.value)).sort((a, b) => a - b);
        const ranges = [];
        for (const ln of uniq) {
          if (ln >= 1 && ln <= tr.state.doc.lines) {
            ranges.push(commentLineDeco.range(tr.state.doc.line(ln).from));
          }
        }
        return Decoration.set(ranges, true);
      }
    }
    return decos;
  },
  provide: (f) => EditorView.decorations.from(f),
});

export const LatexEditor = forwardRef<LatexEditorHandle, LatexEditorProps>(function LatexEditor(
  {
    wsUrl,
    filePath,
    initialContent,
    userName,
    userColor,
    readOnly,
    diagnostics,
    commentedLines,
    pendingJump,
    onJumpHandled,
    getCompletionIndex,
    onContentSnapshot,
    onPeersChange,
    onSaveAndCompile,
    onCompile,
    onForwardSyncTex,
    onRequestNewComment,
  },
  ref,
) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const callbacksRef = useRef({
    onContentSnapshot,
    onPeersChange,
    onSaveAndCompile,
    onCompile,
    onForwardSyncTex,
    onRequestNewComment,
    onJumpHandled,
    getCompletionIndex,
  });

  const [cursor, setCursor] = useState({ line: 1, col: 1 });
  const [wordCount, setWordCount] = useState(0);
  const [collabStatus, setCollabStatus] = useState<CollabStatus>('connecting');
  const [synced, setSynced] = useState(false);
  const [symbolPaletteOpen, setSymbolPaletteOpen] = useState(false);
  const [mathContext, setMathContext] = useState<MathContext | null>(null);
  const [mathPreviewEnabled, setMathPreviewEnabled] = useState(true);

  callbacksRef.current = {
    onContentSnapshot,
    onPeersChange,
    onSaveAndCompile,
    onCompile,
    onForwardSyncTex,
    onRequestNewComment,
    onJumpHandled,
    getCompletionIndex,
  };

  useEffect(() => {
    if (!containerRef.current) return;

    const provider = new WebSocketYjsProvider(
      wsUrl,
      { name: userName, color: userColor },
      {
        onStatus: setCollabStatus,
        onSynced: setSynced,
        onPeers: (peers) => callbacksRef.current.onPeersChange(peers),
      },
    );

    const undoManager = new Y.UndoManager(provider.ytext);
    const completionSource = createLatexCompletionSource(() =>
      callbacksRef.current.getCompletionIndex(),
    );

    const triggerComment = (view: EditorView) => {
      const sel = view.state.selection.main;
      const startLine = view.state.doc.lineAt(sel.from).number;
      const endLine = view.state.doc.lineAt(sel.to).number;
      const quote =
        sel.from !== sel.to
          ? view.state.sliceDoc(sel.from, sel.to).slice(0, 180)
          : view.state.doc.line(startLine).text.trim().slice(0, 180);
      callbacksRef.current.onRequestNewComment({
        filePath,
        lineStart: startLine,
        lineEnd: endLine,
        quote,
      });
    };

    const state = EditorState.create({
      doc: provider.ytext.toString(),
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        drawSelection(),
        foldGutter(),
        indentOnInput(),
        bracketMatching(),
        closeBrackets(),
        highlightSelectionMatches(),
        lintGutter(),
        commentedLinesField,
        EditorState.readOnly.of(readOnly),
        EditorView.editable.of(!readOnly),
        wrapCompartment.of(EditorView.lineWrapping),
        latexLanguageSupport,
        yCollab(provider.ytext, provider.awareness, { undoManager }),
        autocompletion({
          override: [completionSource],
          activateOnTyping: true,
        }),
        keymap.of([
          {
            key: 'Mod-s',
            preventDefault: true,
            run: () => {
              callbacksRef.current.onSaveAndCompile();
              return true;
            },
          },
          {
            key: 'Mod-Enter',
            preventDefault: true,
            run: () => {
              callbacksRef.current.onCompile();
              return true;
            },
          },
          {
            key: 'Mod-Alt-j',
            preventDefault: true,
            run: (view) => {
              const pos = view.state.selection.main.head;
              const lineObj = view.state.doc.lineAt(pos);
              callbacksRef.current.onForwardSyncTex(lineObj.number, pos - lineObj.from + 1);
              return true;
            },
          },
          {
            key: 'Mod-Shift-m',
            preventDefault: true,
            run: (view) => {
              if (!readOnly) triggerComment(view);
              return true;
            },
          },
          ...yUndoManagerKeymap,
          indentWithTab,
          ...closeBracketsKeymap,
          ...defaultKeymap,
          ...searchKeymap,
          ...foldKeymap,
          ...completionKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            const text = update.state.doc.toString();
            const isLocalEdit = update.transactions.some(
              (tr) =>
                tr.isUserEvent('input') ||
                tr.isUserEvent('delete') ||
                tr.isUserEvent('move') ||
                tr.isUserEvent('undo') ||
                tr.isUserEvent('redo'),
            );
            callbacksRef.current.onContentSnapshot(text, isLocalEdit);
            const trimmed = text.trim();
            setWordCount(trimmed ? trimmed.split(/\s+/).length : 0);
          }
          if (update.selectionSet || update.docChanged) {
            const pos = update.state.selection.main.head;
            const lineObj = update.state.doc.lineAt(pos);
            setCursor({ line: lineObj.number, col: pos - lineObj.from + 1 });
            setMathContext(extractMathAtOffset(update.state.doc.toString(), pos));
          }
        }),
      ],
    });

    const view = new EditorView({
      state,
      parent: containerRef.current,
    });
    viewRef.current = view;

    const initialTrimmed = initialContent.trim();
    setWordCount(initialTrimmed ? initialTrimmed.split(/\s+/).length : 0);

    return () => {
      callbacksRef.current.onPeersChange([]);
      undoManager.destroy();
      view.destroy();
      provider.destroy();
      viewRef.current = null;
    };
    // Reconnect CRDT session only when file path, room URL, or readOnly mode changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wsUrl, filePath, readOnly]);

  // Apply parsed Rust diagnostics inline.
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const doc = view.state.doc;
    const cmDiags: CmDiagnostic[] = [];
    for (const d of diagnostics) {
      if (d.file !== filePath && !(d.file === '' && filePath.endsWith('.tex'))) {
        continue;
      }
      const lineNum = Math.min(Math.max(d.line ?? 1, 1), doc.lines);
      const lineObj = doc.line(lineNum);
      cmDiags.push({
        from: lineObj.from,
        to: Math.max(lineObj.to, lineObj.from),
        severity: d.severity === 'error' ? 'error' : d.severity === 'warning' ? 'warning' : 'info',
        message: d.context ? `${d.message}\n${d.context}` : d.message,
      });
    }
    view.dispatch(setDiagnostics(view.state, cmDiags));
  }, [diagnostics, filePath, synced]);

  // Highlight lines with open comment threads.
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({ effects: setCommentLinesEffect.of(commentedLines) });
  }, [commentedLines, filePath, synced]);

  // Execute deferred cross-file jump only once the CRDT document has finished syncing.
  useEffect(() => {
    const view = viewRef.current;
    if (!view || !synced || !pendingJump || pendingJump.file !== filePath) return;
    const raf = requestAnimationFrame(() => {
      const safeLine = Math.min(Math.max(pendingJump.line, 1), view.state.doc.lines);
      const lineObj = view.state.doc.line(safeLine);
      const pos = Math.min(
        lineObj.from + Math.max((pendingJump.col ?? 1) - 1, 0),
        lineObj.to,
      );
      view.dispatch({
        selection: { anchor: pos },
        effects: EditorView.scrollIntoView(pos, { y: 'center' }),
      });
      view.focus();
      callbacksRef.current.onJumpHandled?.();
    });
    return () => cancelAnimationFrame(raf);
  }, [synced, pendingJump, filePath]);

  useImperativeHandle(ref, () => ({
    jumpToLine(line: number, column = 1) {
      const view = viewRef.current;
      if (!view) return;
      const safeLine = Math.min(Math.max(line, 1), view.state.doc.lines);
      const lineObj = view.state.doc.line(safeLine);
      const pos = Math.min(lineObj.from + Math.max(column - 1, 0), lineObj.to);
      view.dispatch({
        selection: { anchor: pos },
        effects: EditorView.scrollIntoView(pos, { y: 'center' }),
      });
      view.focus();
    },
    jumpToOffset(offset: number) {
      const view = viewRef.current;
      if (!view) return;
      const pos = Math.min(Math.max(offset, 0), view.state.doc.length);
      view.dispatch({
        selection: { anchor: pos },
        effects: EditorView.scrollIntoView(pos, { y: 'center' }),
      });
      view.focus();
    },
    getCursorPosition() {
      const view = viewRef.current;
      if (!view) return { line: 1, column: 1 };
      const pos = view.state.selection.main.head;
      const lineObj = view.state.doc.lineAt(pos);
      return { line: lineObj.number, column: pos - lineObj.from + 1 };
    },
    insertSnippet(snippet: string, wrapSelection?: [string, string]) {
      const view = viewRef.current;
      if (!view || readOnly) return;
      const sel = view.state.selection.main;
      if (wrapSelection && sel.from !== sel.to) {
        const selectedText = view.state.sliceDoc(sel.from, sel.to);
        const inserted = `${wrapSelection[0]}${selectedText}${wrapSelection[1]}`;
        view.dispatch({
          changes: { from: sel.from, to: sel.to, insert: inserted },
          selection: { anchor: sel.from + inserted.length },
        });
      } else {
        const inserted = wrapSelection ? `${wrapSelection[0]}${wrapSelection[1]}` : snippet;
        const cursorOffset = wrapSelection ? wrapSelection[0].length : inserted.length;
        view.dispatch({
          changes: { from: sel.from, to: sel.to, insert: inserted },
          selection: { anchor: sel.from + cursorOffset },
        });
      }
      view.focus();
    },
  }));

  const insert = (snippet: string, wrap?: [string, string]) => {
    const view = viewRef.current;
    if (!view || readOnly) return;
    const sel = view.state.selection.main;
    if (wrap && sel.from !== sel.to) {
      const selected = view.state.sliceDoc(sel.from, sel.to);
      const inserted = `${wrap[0]}${selected}${wrap[1]}`;
      view.dispatch({
        changes: { from: sel.from, to: sel.to, insert: inserted },
        selection: { anchor: sel.from + inserted.length },
      });
    } else if (wrap) {
      const inserted = `${wrap[0]}${wrap[1]}`;
      view.dispatch({
        changes: { from: sel.from, to: sel.to, insert: inserted },
        selection: { anchor: sel.from + wrap[0].length },
      });
    } else {
      view.dispatch({
        changes: { from: sel.from, to: sel.to, insert: snippet },
        selection: { anchor: sel.from + snippet.length },
      });
    }
    view.focus();
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', flex: 1, minHeight: 0 }}>
      <div className="editor-toolbar">
        <div className="editor-file-tab" title={filePath}>
          <FileCode2 size={14} style={{ color: 'var(--accent-primary)', flexShrink: 0 }} />
          <span>{filePath}</span>
          {readOnly && <span className="tree-badge">view only</span>}
        </div>

        <div className="toolbar-group">
          <button
            className="btn-icon"
            title="Bold (\textbf{})"
            aria-label="Bold"
            disabled={readOnly}
            onClick={() => insert('', ['\\textbf{', '}'])}
          >
            <Bold size={14} />
          </button>
          <button
            className="btn-icon"
            title="Italic (\emph{})"
            aria-label="Italic"
            disabled={readOnly}
            onClick={() => insert('', ['\\emph{', '}'])}
          >
            <Italic size={14} />
          </button>
          <button
            className="btn-icon"
            title="Insert equation block"
            aria-label="Insert equation"
            disabled={readOnly}
            onClick={() =>
              insert('\n\\begin{equation}\n  \n  \\label{eq:new}\n\\end{equation}\n')
            }
          >
            <Sigma size={14} />
          </button>
          <button
            className={`btn-icon ${symbolPaletteOpen ? 'active' : ''}`}
            title="Insert LaTeX symbol"
            aria-label="Symbol palette"
            disabled={readOnly}
            onClick={() => setSymbolPaletteOpen((o) => !o)}
          >
            <Omega size={14} />
          </button>
          <button
            className="btn-icon"
            title="Insert figure"
            aria-label="Insert figure"
            disabled={readOnly}
            onClick={() =>
              insert(
                '\n\\begin{figure}[h]\n  \\centering\n  \\caption{Caption}\n  \\label{fig:new}\n\\end{figure}\n',
              )
            }
          >
            <ImageIcon size={14} />
          </button>
          <button
            className="btn-icon"
            title="Insert table"
            aria-label="Insert table"
            disabled={readOnly}
            onClick={() =>
              insert(
                '\n\\begin{table}[h]\n  \\centering\n  \\caption{Caption}\n  \\label{tab:new}\n  \\begin{tabular}{@{}lc@{}}\n    \\toprule\n    Item & Value \\\\\n    \\midrule\n    A & 1 \\\\\n    \\bottomrule\n  \\end{tabular}\n\\end{table}\n',
              )
            }
          >
            <Table2 size={14} />
          </button>
          <div className="toolbar-sep" />
          <button
            className="btn-icon"
            title="Add comment on selection (Ctrl+Shift+M)"
            aria-label="Add comment"
            disabled={readOnly}
            onClick={() => {
              const view = viewRef.current;
              if (!view) return;
              const sel = view.state.selection.main;
              const startLine = view.state.doc.lineAt(sel.from).number;
              const endLine = view.state.doc.lineAt(sel.to).number;
              const quote =
                sel.from !== sel.to
                  ? view.state.sliceDoc(sel.from, sel.to).slice(0, 180)
                  : view.state.doc.line(startLine).text.trim().slice(0, 180);
              onRequestNewComment({ filePath, lineStart: startLine, lineEnd: endLine, quote });
            }}
          >
            <MessageSquarePlus size={14} />
          </button>
          <button
            className="btn-icon"
            title="Jump to PDF position (Ctrl+Alt+J)"
            aria-label="SyncTeX forward"
            onClick={() => {
              const view = viewRef.current;
              if (!view) return;
              const pos = view.state.selection.main.head;
              const lineObj = view.state.doc.lineAt(pos);
              onForwardSyncTex(lineObj.number, pos - lineObj.from + 1);
            }}
          >
            <Crosshair size={14} />
          </button>
        </div>
        {symbolPaletteOpen && !readOnly && (
          <SymbolPalette
            onInsert={(snippet) => insert(snippet)}
            onClose={() => setSymbolPaletteOpen(false)}
          />
        )}
      </div>

      <div className="editor-mount-wrap" ref={containerRef} />

      {mathPreviewEnabled && mathContext && (
        <MathPreviewBar
          math={mathContext}
          onDismiss={() => setMathPreviewEnabled(false)}
        />
      )}

      <div className="editor-status-bar">
        <div className="status-group">
          <span>
            Ln {cursor.line}, Col {cursor.col}
          </span>
          <span>{wordCount} words</span>
        </div>
        <div className="status-group">
          {!mathPreviewEnabled && (
            <button
              style={{ fontSize: 11, color: 'var(--accent-primary)' }}
              onClick={() => setMathPreviewEnabled(true)}
            >
              Show math preview
            </button>
          )}
          <span className={`sync-indicator ${collabStatus}`}>
            <span className="sync-dot" />
            {collabStatus === 'connected'
              ? synced
                ? 'Synced live'
                : 'Syncing...'
              : collabStatus === 'connecting'
                ? 'Connecting...'
                : 'Offline'}
          </span>
          <span>UTF-8</span>
        </div>
      </div>
    </div>
  );
});

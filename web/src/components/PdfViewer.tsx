import { useEffect, useRef, useState } from 'react';
import * as pdfjsLib from 'pdfjs-dist';
import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import { Download, FileText, Maximize2, Minus, Play, Plus } from 'lucide-react';
import type { SyncTexForwardTarget } from '../api/types';

pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

interface PdfViewerProps {
  pdfBytes: ArrayBuffer | null;
  pdfDownloadUrl: string | null;
  compiling: boolean;
  highlightTarget: { target: SyncTexForwardTarget; seq: number } | null;
  onCompile: () => void;
  onInverseSyncTex: (page: number, x: number, y: number) => void;
}

interface PdfPageCanvasProps {
  doc: pdfjsLib.PDFDocumentProxy;
  pageNumber: number;
  scale: number;
  dpr: number;
  highlight: { target: SyncTexForwardTarget; seq: number } | null;
  onDoubleClickPoint: (page: number, x: number, y: number) => void;
}

function PdfPageCanvas({
  doc,
  pageNumber,
  scale,
  dpr,
  highlight,
  onDoubleClickPoint,
}: PdfPageCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [size, setSize] = useState({ width: 595 * scale, height: 842 * scale });

  useEffect(() => {
    let cancelled = false;
    let renderTask: pdfjsLib.RenderTask | null = null;

    (async () => {
      const page = await doc.getPage(pageNumber);
      if (cancelled) return;
      const viewport = page.getViewport({ scale });
      const outputScale = dpr || 1;
      const pixelWidth = Math.floor(viewport.width * outputScale);
      const pixelHeight = Math.floor(viewport.height * outputScale);
      const cssWidth = pixelWidth / outputScale;
      const cssHeight = pixelHeight / outputScale;
      setSize({ width: cssWidth, height: cssHeight });

      const canvas = canvasRef.current;
      if (!canvas) return;
      canvas.width = pixelWidth;
      canvas.height = pixelHeight;
      canvas.style.width = `${cssWidth}px`;
      canvas.style.height = `${cssHeight}px`;

      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, pixelWidth, pixelHeight);

      const transform =
        outputScale !== 1 ? [outputScale, 0, 0, outputScale, 0, 0] : undefined;

      renderTask = page.render({ canvasContext: ctx, viewport, transform });
      await renderTask.promise;
    })().catch(() => {
      // Ignore canceled render tasks when zoom/doc changes rapidly.
    });

    return () => {
      cancelled = true;
      renderTask?.cancel();
    };
  }, [doc, pageNumber, scale, dpr]);

  const showHighlight = highlight && highlight.target.page === pageNumber;
  const hlStyle = showHighlight
    ? {
        left: `${Math.max(0, highlight.target.h - 4) * scale}px`,
        top: `${Math.max(0, highlight.target.v - highlight.target.height - 4) * scale}px`,
        width: `${Math.max(highlight.target.width + 8, 80) * scale}px`,
        height: `${Math.max(highlight.target.height + 8, 16) * scale}px`,
      }
    : undefined;

  return (
    <div
      className="pdf-page-wrap"
      data-page={pageNumber}
      style={{ width: size.width, height: size.height }}
      onDoubleClick={(e) => {
        const rect = e.currentTarget.getBoundingClientRect();
        const xPt = (e.clientX - rect.left) / scale;
        const yPt = (e.clientY - rect.top) / scale;
        onDoubleClickPoint(pageNumber, xPt, yPt);
      }}
      title="Double-click to jump to source (SyncTeX)"
    >
      <canvas ref={canvasRef} />
      {showHighlight && (
        <div key={highlight.seq} className="synctex-highlight" style={hlStyle} />
      )}
    </div>
  );
}

export function PdfViewer({
  pdfBytes,
  pdfDownloadUrl,
  compiling,
  highlightTarget,
  onCompile,
  onInverseSyncTex,
}: PdfViewerProps) {
  const [pdfDoc, setPdfDoc] = useState<pdfjsLib.PDFDocumentProxy | null>(null);
  const [numPages, setNumPages] = useState(0);
  const [currentPage, setCurrentPage] = useState(1);
  const [scale, setScale] = useState(1.15);
  const [dpr, setDpr] = useState(() => window.devicePixelRatio || 1);
  const [viewerMode, setViewerMode] = useState<'pdfjs' | 'native'>('pdfjs');
  const [blobUrl, setBlobUrl] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const docRef = useRef<pdfjsLib.PDFDocumentProxy | null>(null);

  // Track devicePixelRatio changes (browser zoom / moving between monitors).
  useEffect(() => {
    const updateDpr = () => setDpr(window.devicePixelRatio || 1);
    let mql = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
    const onMqlChange = () => {
      updateDpr();
      mql.removeEventListener('change', onMqlChange);
      mql = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      mql.addEventListener('change', onMqlChange);
    };
    mql.addEventListener('change', onMqlChange);
    window.addEventListener('resize', updateDpr);
    return () => {
      mql.removeEventListener('change', onMqlChange);
      window.removeEventListener('resize', updateDpr);
    };
  }, []);

  // Manage Blob URL for native browser PDF viewer mode.
  useEffect(() => {
    if (!pdfBytes) {
      setBlobUrl(null);
      return;
    }
    const url = URL.createObjectURL(new Blob([pdfBytes], { type: 'application/pdf' }));
    setBlobUrl(url);
    return () => {
      URL.revokeObjectURL(url);
    };
  }, [pdfBytes]);

  useEffect(() => {
    return () => {
      if (docRef.current) {
        void docRef.current.destroy();
        docRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    if (!pdfBytes) {
      if (docRef.current) {
        void docRef.current.destroy();
        docRef.current = null;
      }
      setPdfDoc(null);
      setNumPages(0);
      setErrorMsg(null);
      return;
    }

    let cancelled = false;
    let resolved = false;
    const savedScroll = stageRef.current?.scrollTop ?? 0;
    const bytesCopy = pdfBytes.slice(0);
    const loadingTask = pdfjsLib.getDocument({ data: bytesCopy });

    loadingTask.promise
      .then((doc) => {
        resolved = true;
        if (cancelled) {
          void doc.destroy();
          return;
        }
        const prev = docRef.current;
        docRef.current = doc;
        setPdfDoc(doc);
        if (prev && prev !== doc) {
          void prev.destroy();
        }
        setNumPages(doc.numPages);
        setCurrentPage((p) => Math.min(Math.max(p, 1), doc.numPages));
        setErrorMsg(null);
        requestAnimationFrame(() => {
          if (stageRef.current) {
            stageRef.current.scrollTop = savedScroll;
          }
        });
      })
      .catch((err) => {
        resolved = true;
        if (!cancelled) {
          setErrorMsg(err instanceof Error ? err.message : 'Unable to render PDF');
        }
      });

    return () => {
      cancelled = true;
      if (!resolved) {
        void loadingTask.destroy();
      }
    };
  }, [pdfBytes]);

  // Scroll to target page on forward SyncTeX.
  useEffect(() => {
    if (!highlightTarget || !stageRef.current || viewerMode !== 'pdfjs') return;
    const pageEl = stageRef.current.querySelector<HTMLDivElement>(
      `[data-page="${highlightTarget.target.page}"]`,
    );
    if (pageEl) {
      pageEl.scrollIntoView({ behavior: 'smooth', block: 'center' });
      setCurrentPage(highlightTarget.target.page);
    }
  }, [highlightTarget, viewerMode]);

  const handleScroll = () => {
    const stage = stageRef.current;
    if (!stage) return;
    const pages = stage.querySelectorAll<HTMLDivElement>('[data-page]');
    const mid = stage.scrollTop + stage.clientHeight * 0.35;
    for (const el of pages) {
      if (el.offsetTop + el.offsetHeight >= mid) {
        const p = Number(el.dataset.page);
        if (p) setCurrentPage(p);
        break;
      }
    }
  };

  const fitWidth = async () => {
    if (!pdfDoc || !stageRef.current) return;
    const page = await pdfDoc.getPage(1);
    const vp = page.getViewport({ scale: 1 });
    const avail = Math.max(stageRef.current.clientWidth - 40, 200);
    setScale(Math.min(Math.max(avail / vp.width, 0.5), 2.5));
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', flex: 1, minHeight: 0 }}>
      <div className="pdf-toolbar">
        <div className="toolbar-group">
          {viewerMode === 'pdfjs' && (
            <>
              <button
                className="btn-icon"
                title="Zoom out"
                aria-label="Zoom out"
                onClick={() => setScale((s) => Math.max(0.5, Number((s - 0.15).toFixed(2))))}
              >
                <Minus size={14} />
              </button>
              <span
                style={{
                  fontSize: 12,
                  minWidth: 42,
                  textAlign: 'center',
                  fontVariantNumeric: 'tabular-nums',
                  color: 'var(--ink-secondary)',
                }}
              >
                {Math.round(scale * 100)}%
              </span>
              <button
                className="btn-icon"
                title="Zoom in"
                aria-label="Zoom in"
                onClick={() => setScale((s) => Math.min(3.0, Number((s + 0.15).toFixed(2))))}
              >
                <Plus size={14} />
              </button>
              <button
                className="btn-icon"
                title="Fit width"
                aria-label="Fit width"
                onClick={() => void fitWidth()}
              >
                <Maximize2 size={13} />
              </button>
            </>
          )}
        </div>

        <div className="pdf-page-indicator">
          {viewerMode === 'pdfjs' ? (numPages > 0 ? `${currentPage} / ${numPages}` : '—') : 'Native'}
        </div>

        <div className="toolbar-group">
          <button
            className={`logs-tab ${viewerMode === 'pdfjs' ? 'active' : ''}`}
            style={{ height: 22, fontSize: 11.5, padding: '0 7px' }}
            title="PDF.js viewer (supports SyncTeX)"
            onClick={() => setViewerMode('pdfjs')}
          >
            PDF.js
          </button>
          <button
            className={`logs-tab ${viewerMode === 'native' ? 'active' : ''}`}
            style={{ height: 22, fontSize: 11.5, padding: '0 7px' }}
            title="Browser native PDF viewer"
            onClick={() => setViewerMode('native')}
          >
            Native
          </button>
          {pdfDownloadUrl && numPages > 0 && (
            <a
              className="btn-icon"
              href={pdfDownloadUrl}
              download
              title="Download PDF"
              aria-label="Download PDF"
            >
              <Download size={14} />
            </a>
          )}
        </div>
      </div>

      {errorMsg ? (
        <div className="pdf-empty">
          <FileText size={28} />
          <h3>PDF preview unavailable</h3>
          <p>{errorMsg}</p>
        </div>
      ) : !pdfDoc ? (
        <div className="pdf-empty">
          <FileText size={32} />
          <h3>{compiling ? 'Compiling PDF...' : 'No PDF compiled yet'}</h3>
          <p>
            Run Compile (or press <code>Ctrl+S</code>) to typeset this project and enable
            bi-directional SyncTeX navigation.
          </p>
          <button className="btn btn-primary" onClick={onCompile} disabled={compiling}>
            <Play size={13} />
            <span>{compiling ? 'Compiling...' : 'Compile now'}</span>
          </button>
        </div>
      ) : viewerMode === 'native' && blobUrl ? (
        <iframe
          title="PDF Preview"
          src={blobUrl}
          style={{ flex: 1, width: '100%', border: 'none', background: '#fff' }}
        />
      ) : (
        <div className="pdf-stage" ref={stageRef} onScroll={handleScroll}>
          {Array.from({ length: numPages }, (_, i) => (
            <PdfPageCanvas
              key={`${i + 1}`}
              doc={pdfDoc}
              pageNumber={i + 1}
              scale={scale}
              dpr={dpr}
              highlight={highlightTarget}
              onDoubleClickPoint={onInverseSyncTex}
            />
          ))}
        </div>
      )}
    </div>
  );
}

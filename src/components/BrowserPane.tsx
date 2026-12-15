import { useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  AppWindow,
  ChevronDown,
  ExternalLink,
  Globe,
  Maximize2,
  Minimize2,
  RotateCw,
  Wrench,
  X,
} from 'lucide-react';
import { openExternalBrowser, openNativeWebview } from '../lib/tauri';
import { useKnightStore } from '../store/knightStore';

export function BrowserPane() {
  const {
    browserOpen,
    browserUrl,
    browserReloadKey,
    openInBrowserPane,
    closeBrowserPane,
    reloadBrowserPane,
    autoReloadBrowser,
    setAutoReloadBrowser,
    consoleErrors,
    addConsoleError,
    clearConsoleErrors,
    sendMessage,
    setActiveTab,
    activeProjectSlug,
  } = useKnightStore();

  const [addressInput, setAddressInput] = useState(browserUrl);
  const [menuOpen, setMenuOpen] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [customWidth, setCustomWidth] = useState<number | null>(null);
  const [dragging, setDragging] = useState(false);
  const sectionRef = useRef<HTMLElement>(null);

  useEffect(() => {
    setAddressInput(browserUrl);
  }, [browserUrl]);

  // Listen to runtime console/window errors forwarded from Knight preview pages
  useEffect(() => {
    const onMessage = (e: MessageEvent) => {
      if (e.data && e.data.type === 'knight-console-error' && e.data.message) {
        addConsoleError({
          message: String(e.data.message),
          source: e.data.source ? String(e.data.source) : undefined,
          line: typeof e.data.line === 'number' ? e.data.line : null,
        });
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, [addConsoleError]);

  useEffect(() => {
    if (!dragging) return;

    const onMove = (e: MouseEvent) => {
      const parentWidth = sectionRef.current?.parentElement?.clientWidth || window.innerWidth;
      const rightEdge = window.innerWidth;
      const next = Math.round(rightEdge - e.clientX);
      const minW = 340;
      const maxW = Math.max(480, Math.round(parentWidth * 0.88));
      setCustomWidth(Math.min(maxW, Math.max(minW, next)));
      setExpanded(false);
    };

    const onUp = () => {
      setDragging(false);
    };

    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
    return () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
  }, [dragging]);

  if (!browserOpen) return null;

  const handleNavigate = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = addressInput.trim();
    if (!trimmed) return;
    const url =
      trimmed.startsWith('http://') || trimmed.startsWith('https://')
        ? trimmed
        : `https://${trimmed}`;
    openInBrowserPane(url);
  };

  const handleExternal = async (target: 'default' | 'safari' | 'chrome') => {
    setMenuOpen(false);
    if (!browserUrl) return;
    await openExternalBrowser(browserUrl, target).catch(console.error);
  };

  const handleNativeWindow = async () => {
    setMenuOpen(false);
    if (!browserUrl) return;
    await openNativeWebview(browserUrl, 'Knight Browser').catch(console.error);
  };

  const toggleExpand = () => {
    setCustomWidth(null);
    setExpanded((v) => !v);
  };

  const widthStyle = expanded
    ? { width: '76%' }
    : customWidth !== null
    ? { width: `${customWidth}px` }
    : { width: '48%' };

  return (
    <section
      ref={sectionRef}
      style={widthStyle}
      className="relative shrink-0 min-w-[340px] h-full border-l border-white/[0.08] bg-[#0c0c0f] flex flex-col"
    >
      {/* Left-edge Drag Resize Handle */}
      <div
        onMouseDown={(e) => {
          e.preventDefault();
          setDragging(true);
        }}
        title="Breite anpassen"
        className={`absolute left-0 top-0 bottom-0 w-1.5 -ml-[3px] z-30 cursor-col-resize transition-colors ${
          dragging ? 'bg-white/40' : 'hover:bg-white/20'
        }`}
      />

      {/* Top Toolbar */}
      <div
        data-tauri-drag-region
        className="h-12 px-3 border-b border-white/[0.08] flex items-center gap-2 bg-[#09090b]"
      >
        <button
          onClick={reloadBrowserPane}
          title="Neu laden"
          className="p-1.5 rounded-md text-zinc-400 hover:text-white hover:bg-white/[0.07] transition"
        >
          <RotateCw className="w-3.5 h-3.5" />
        </button>

        <form onSubmit={handleNavigate} className="flex-1 min-w-0">
          <div className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg bg-[#141419] border border-white/[0.08] focus-within:border-white/25 transition">
            <Globe className="w-3.5 h-3.5 text-zinc-500 shrink-0" />
            <input
              type="text"
              value={addressInput}
              onChange={(e) => setAddressInput(e.target.value)}
              placeholder="http://127.0.0.1:... oder URL eingeben"
              className="w-full bg-transparent text-[12px] font-mono text-zinc-200 focus:outline-none placeholder:text-zinc-600"
            />
          </div>
        </form>

        <button
          onClick={() => setAutoReloadBrowser(!autoReloadBrowser)}
          title={
            autoReloadBrowser
              ? 'Auto-Reload bei Agent-Abschluss aktiv'
              : 'Auto-Reload deaktiviert'
          }
          className={`px-2 py-1 rounded-md border text-[11px] font-mono transition ${
            autoReloadBrowser
              ? 'bg-white/[0.08] border-white/15 text-white'
              : 'bg-transparent border-white/[0.06] text-zinc-500 hover:text-zinc-300'
          }`}
        >
          Auto
        </button>

        <button
          onClick={toggleExpand}
          title={expanded ? 'Standardgröße' : 'Vergrößern'}
          className="p-1.5 rounded-md text-zinc-400 hover:text-white hover:bg-white/[0.07] transition"
        >
          {expanded ? (
            <Minimize2 className="w-3.5 h-3.5" />
          ) : (
            <Maximize2 className="w-3.5 h-3.5" />
          )}
        </button>

        {/* Top-right Open in Safari / Chrome / Native */}
        <div className="relative">
          <button
            onClick={() => setMenuOpen((o) => !o)}
            className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-[12px] text-zinc-100 transition"
          >
            <ExternalLink className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">Öffnen</span>
            <ChevronDown className="w-3 h-3 text-zinc-400" />
          </button>

          {menuOpen && (
            <div className="absolute right-0 mt-1.5 w-48 rounded-xl bg-[#121217] border border-white/[0.12] shadow-2xl py-1 z-50 text-[12.5px]">
              <button
                onClick={() => handleExternal('safari')}
                className="w-full text-left px-3 py-2 text-zinc-200 hover:bg-white/[0.07] flex items-center justify-between"
              >
                <span>In Safari öffnen</span>
                <ExternalLink className="w-3.5 h-3.5 text-zinc-500" />
              </button>
              <button
                onClick={() => handleExternal('chrome')}
                className="w-full text-left px-3 py-2 text-zinc-200 hover:bg-white/[0.07] flex items-center justify-between"
              >
                <span>In Chrome öffnen</span>
                <ExternalLink className="w-3.5 h-3.5 text-zinc-500" />
              </button>
              <button
                onClick={() => handleExternal('default')}
                className="w-full text-left px-3 py-2 text-zinc-200 hover:bg-white/[0.07] flex items-center justify-between"
              >
                <span>Standard-Browser</span>
                <ExternalLink className="w-3.5 h-3.5 text-zinc-500" />
              </button>
              <div className="my-1 border-t border-white/[0.08]" />
              <button
                onClick={handleNativeWindow}
                className="w-full text-left px-3 py-2 text-zinc-200 hover:bg-white/[0.07] flex items-center justify-between"
              >
                <span>Natives Webview-Fenster</span>
                <AppWindow className="w-3.5 h-3.5 text-zinc-500" />
              </button>
            </div>
          )}
        </div>

        <button
          onClick={closeBrowserPane}
          title="Browser schließen"
          className="p-1.5 rounded-md text-zinc-500 hover:text-white hover:bg-white/[0.07] transition"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* Viewport */}
      <div className="flex-1 min-h-0 bg-[#09090b] relative flex flex-col">
        {dragging && <div className="absolute inset-0 z-20 cursor-col-resize" />}
        <div className="flex-1 min-h-0 relative">
          {browserUrl ? (
            <iframe
              key={`${browserUrl}-${browserReloadKey}`}
              src={browserUrl}
              title="Knight In-App Browser"
              className="w-full h-full border-0 bg-white"
              sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
            />
          ) : (
            <div className="h-full flex flex-col items-center justify-center text-center px-6">
              <div className="w-10 h-10 rounded-full border border-white/15 flex items-center justify-center mb-3">
                <Globe className="w-4 h-4 text-zinc-400" />
              </div>
              <p className="text-[13px] text-zinc-300 font-medium">
                Knight In-App-Browser
              </p>
              <p className="text-[12px] text-zinc-500 mt-1 max-w-xs">
                Fertige Projekte, lokale Dev-Server oder dein Live Usage Counter erscheinen direkt hier.
              </p>
            </div>
          )}
        </div>

        {/* Caught Runtime Console Error Strip */}
        {consoleErrors.length > 0 && (
          <div className="shrink-0 border-t border-rose-500/25 bg-[#120d10] px-3 py-2 flex items-center justify-between gap-2.5">
            <div className="flex items-center gap-2 min-w-0">
              <AlertTriangle className="w-3.5 h-3.5 text-rose-400 shrink-0" />
              <div className="min-w-0">
                <div className="text-[11px] font-mono text-rose-200 truncate">
                  {consoleErrors[consoleErrors.length - 1].message}
                </div>
                <div className="text-[10px] font-mono text-rose-400/70">
                  {consoleErrors.length} Browser-Fehler erfasst
                  {consoleErrors[consoleErrors.length - 1].line
                    ? ` · Zeile ${consoleErrors[consoleErrors.length - 1].line}`
                    : ''}
                </div>
              </div>
            </div>
            <div className="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                onClick={() => {
                  const formatted = consoleErrors
                    .map(
                      (err, i) =>
                        `${i + 1}. ${err.message}${err.source ? ` (${err.source}${err.line ? `:${err.line}` : ''})` : ''}`
                    )
                    .join('\n');
                  const target = activeProjectSlug ? ` im Projekt ${activeProjectSlug}` : '';
                  setActiveTab('command');
                  clearConsoleErrors();
                  sendMessage(
                    `Im In-App-Browser${target} sind folgende Console-/Runtime-Fehler aufgetreten — bitte analysieren und direkt beheben:\n\n\`\`\`text\n${formatted}\n\`\`\``
                  );
                }}
                className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-white text-black text-[11px] font-medium hover:bg-zinc-200 transition"
              >
                <Wrench className="w-3 h-3" />
                An Knight &amp; fixen
              </button>
              <button
                type="button"
                onClick={clearConsoleErrors}
                title="Ausblenden"
                className="p-1 rounded text-zinc-500 hover:text-zinc-200 transition"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

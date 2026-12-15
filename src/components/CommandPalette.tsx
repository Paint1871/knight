import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  Bot,
  Command,
  Cpu,
  FolderOpen,
  Globe,
  MessageSquarePlus,
  Play,
  Search,
  Settings,
  Sparkles,
  Square,
  Zap,
} from 'lucide-react';
import { useKnightStore } from '../store/knightStore';

interface PaletteItem {
  id: string;
  section: string;
  label: string;
  hint?: string;
  icon: typeof Command;
  run: () => void;
}

export function CommandPalette() {
  const {
    commandPaletteOpen,
    setCommandPaletteOpen,
    setActiveTab,
    newSession,
    switchSession,
    sessions,
    projects,
    agents,
    cancelAgent,
    openInBrowserPane,
    openLiveUsagePage,
    setActiveProjectSlug,
    settings,
    saveSettings,
    discoveredClis,
    apiProviders,
    presets,
    devServers,
    startDevServer,
    stopDevServer,
    sendMessage,
  } = useKnightStore();

  const [query, setQuery] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (commandPaletteOpen) {
      setQuery('');
      setSelectedIdx(0);
      setTimeout(() => inputRef.current?.focus(), 10);
    }
  }, [commandPaletteOpen]);

  const items = useMemo<PaletteItem[]>(() => {
    const out: PaletteItem[] = [
      {
        id: 'new-chat',
        section: 'Aktionen',
        label: 'Neuen Chat starten',
        hint: '⌘N',
        icon: MessageSquarePlus,
        run: () => newSession(),
      },
      {
        id: 'open-usage-html',
        section: 'Aktionen',
        label: 'Live HTML Usage Counter öffnen',
        hint: '/usage',
        icon: Activity,
        run: () => {
          openLiveUsagePage();
        },
      },
      {
        id: 'toggle-knight-mode',
        section: 'Aktionen',
        label:
          settings?.knightMode === 'direct'
            ? 'Modus wechseln → Orchestrator (Knight plant)'
            : 'Modus wechseln → Direkt (Prompt 1:1 an Sub-Agent)',
        hint: settings?.knightMode === 'direct' ? 'Direkt' : 'Orchestrator',
        icon: Bot,
        run: () => {
          if (settings) {
            saveSettings({
              ...settings,
              knightMode: settings.knightMode === 'direct' ? 'orchestrator' : 'direct',
            });
          }
        },
      },
      {
        id: 'toggle-auto-dispatch',
        section: 'Aktionen',
        label: settings?.autoDispatch
          ? 'Auto-Dispatch deaktivieren'
          : 'Auto-Dispatch aktivieren (Agents direkt starten)',
        hint: 'Auto',
        icon: Zap,
        run: () => {
          if (settings) {
            saveSettings({ ...settings, autoDispatch: !settings.autoDispatch });
          }
        },
      },
      {
        id: 'nav-command',
        section: 'Navigation',
        label: 'Command / Chat',
        icon: Command,
        run: () => setActiveTab('command'),
      },
      {
        id: 'nav-agents',
        section: 'Navigation',
        label: 'Sub-Agents & Live Logs',
        icon: Bot,
        run: () => setActiveTab('agents'),
      },
      {
        id: 'nav-providers',
        section: 'Navigation',
        label: 'Providers & API-Keys',
        icon: Cpu,
        run: () => setActiveTab('providers'),
      },
      {
        id: 'nav-usage',
        section: 'Navigation',
        label: 'Usage & Cost Counter',
        icon: Activity,
        run: () => setActiveTab('usage'),
      },
      {
        id: 'nav-settings',
        section: 'Navigation',
        label: 'Settings & Speech-to-Text',
        icon: Settings,
        run: () => setActiveTab('settings'),
      },
    ];

    for (const a of agents) {
      if (a.status === 'running' || a.status === 'queued') {
        out.push({
          id: `stop-${a.id}`,
          section: 'Laufende Agents',
          label: `Stop: ${a.role} (${a.projectSlug})`,
          hint: a.currentActivity || a.model,
          icon: Square,
          run: () => cancelAgent(a.id),
        });
      }
    }

    for (const p of projects) {
      out.push({
        id: `proj-focus-${p.slug}`,
        section: 'Projekte',
        label: `Projekt fokussieren: ${p.slug}`,
        hint: p.files?.length ? `${p.files.length} Dateien` : undefined,
        icon: FolderOpen,
        run: () => {
          setActiveProjectSlug(p.slug);
          setActiveTab('command');
        },
      });
      if (p.previewUrl) {
        out.push({
          id: `proj-preview-${p.slug}`,
          section: 'Projekte',
          label: `Im Browser öffnen: ${p.slug}`,
          hint: 'Preview',
          icon: Globe,
          run: () => openInBrowserPane(p.previewUrl!),
        });
      }
      if (p.hasPackageJson) {
        const running = devServers.some((d) => d.projectSlug === p.slug && d.running);
        out.push({
          id: `proj-dev-${p.slug}`,
          section: 'Dev-Server',
          label: running ? `Dev-Server stoppen: ${p.slug}` : `Dev-Server starten: ${p.slug}`,
          hint: running ? 'Läuft' : 'Start',
          icon: running ? Square : Play,
          run: () => {
            if (running) {
              stopDevServer(p.slug);
            } else {
              startDevServer(p.slug);
            }
          },
        });
      }
    }

    for (const preset of presets) {
      out.push({
        id: `preset-${preset.id}`,
        section: 'Workflow-Presets',
        label: preset.name,
        hint: preset.reasoningEffort || 'Preset',
        icon: Sparkles,
        run: () => {
          setActiveTab('command');
          sendMessage(preset.promptTemplate);
        },
      });
    }

    for (const s of sessions.slice(0, 10)) {
      out.push({
        id: `session-${s.id}`,
        section: 'Gespeicherte Chats',
        label: s.title,
        hint: s.activeProjectSlug || undefined,
        icon: Command,
        run: () => switchSession(s.id),
      });
    }

    for (const cli of discoveredClis) {
      if (!cli.available) continue;
      const firstModel = cli.models?.[0]?.id || cli.defaultModels[0];
      if (firstModel && settings) {
        out.push({
          id: `model-cli-${cli.id}`,
          section: 'Knight Modell wechseln',
          label: `${cli.name} (${firstModel})`,
          hint: 'CLI',
          icon: Cpu,
          run: () =>
            saveSettings({
              ...settings,
              knightProvider: cli.id,
              knightModel: firstModel,
            }),
        });
      }
    }

    for (const p of apiProviders) {
      if (!p.enabled || !p.apiKey.trim()) continue;
      for (const m of p.models.slice(0, 2)) {
        if (settings) {
          out.push({
            id: `model-api-${p.id}-${m}`,
            section: 'Knight Modell wechseln',
            label: `${p.name} · ${m}`,
            hint: 'API',
            icon: Cpu,
            run: () =>
              saveSettings({
                ...settings,
                knightProvider: p.id,
                knightModel: m,
              }),
          });
        }
      }
    }

    return out;
  }, [
    agents,
    apiProviders,
    cancelAgent,
    devServers,
    discoveredClis,
    newSession,
    openInBrowserPane,
    openLiveUsagePage,
    presets,
    projects,
    saveSettings,
    sendMessage,
    sessions,
    setActiveProjectSlug,
    setActiveTab,
    settings,
    startDevServer,
    stopDevServer,
    switchSession,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items.slice(0, 14);
    return items
      .filter(
        (i) =>
          i.label.toLowerCase().includes(q) ||
          i.section.toLowerCase().includes(q) ||
          (i.hint && i.hint.toLowerCase().includes(q))
      )
      .slice(0, 14);
  }, [items, query]);

  useEffect(() => {
    if (selectedIdx >= filtered.length) {
      setSelectedIdx(Math.max(0, filtered.length - 1));
    }
  }, [filtered.length, selectedIdx]);

  if (!commandPaletteOpen) return null;

  const execute = (item?: PaletteItem) => {
    if (!item) return;
    setCommandPaletteOpen(false);
    item.run();
  };

  return (
    <div
      onClick={() => setCommandPaletteOpen(false)}
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-start justify-center pt-[14vh] px-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl rounded-2xl bg-[#0c0c0e]/95 border border-white/[0.11] shadow-2xl overflow-hidden knight-composer-glow"
      >
        <div className="px-4 py-3 border-b border-white/[0.08] flex items-center gap-3">
          <Search className="w-4 h-4 text-white/45 shrink-0" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                setCommandPaletteOpen(false);
              } else if (e.key === 'ArrowDown') {
                e.preventDefault();
                setSelectedIdx((i) => Math.min(filtered.length - 1, i + 1));
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                setSelectedIdx((i) => Math.max(0, i - 1));
              } else if (e.key === 'Enter') {
                e.preventDefault();
                execute(filtered[selectedIdx]);
              }
            }}
            placeholder="Befehl, Projekt, Chat oder Modell suchen..."
            className="w-full bg-transparent text-[13.5px] text-white placeholder:text-white/35 focus:outline-none"
          />
          <span className="text-[11px] font-mono text-white/35 shrink-0">ESC</span>
        </div>

        <div className="max-h-80 overflow-y-auto p-1.5 space-y-0.5">
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-[12.5px] text-white/40">
              Keine Treffer
            </div>
          ) : (
            filtered.map((item, idx) => {
              const Icon = item.icon;
              const active = idx === selectedIdx;
              return (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onClick={() => execute(item)}
                  className={`w-full text-left px-3 py-2 rounded-xl flex items-center justify-between gap-3 transition ${
                    active ? 'bg-white/[0.09] text-white' : 'text-white/75 hover:bg-white/[0.05]'
                  }`}
                >
                  <span className="flex items-center gap-2.5 min-w-0">
                    <Icon className="w-3.5 h-3.5 text-white/50 shrink-0" />
                    <span className="text-[12.5px] truncate">{item.label}</span>
                  </span>
                  <span className="flex items-center gap-2 shrink-0 text-[11px] font-mono text-white/40">
                    {item.hint && <span>{item.hint}</span>}
                    <span className="text-white/25">{item.section}</span>
                  </span>
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}

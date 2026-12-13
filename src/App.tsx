import { useEffect } from 'react';
import { AgentPanel } from './components/AgentPanel';
import { BrowserPane } from './components/BrowserPane';
import { CommandPalette } from './components/CommandPalette';
import { KnightChat } from './components/KnightChat';
import { ProvidersView } from './components/ProvidersView';
import { SettingsView } from './components/SettingsView';
import { Sidebar } from './components/Sidebar';
import { UsageDashboard } from './components/UsageDashboard';
import { useKnightStore } from './store/knightStore';

export function App() {
  const { activeTab, init, initialized, setCommandPaletteOpen, commandPaletteOpen, newSession } =
    useKnightStore();

  useEffect(() => {
    init();
  }, [init]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCommandPaletteOpen(!commandPaletteOpen);
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'n') {
        e.preventDefault();
        newSession();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [commandPaletteOpen, newSession, setCommandPaletteOpen]);

  if (!initialized) {
    return (
      <div className="h-screen w-screen bg-[#09090b] flex items-center justify-center">
        <div className="flex items-center gap-3">
          <img
            src="/knight-logo.png"
            alt="Knight"
            className="w-7 h-7 rounded-lg object-cover knight-orb animate-pulse border border-white/15"
          />
          <span className="text-[13px] tracking-[0.08em] uppercase text-zinc-300">
            Initializing Knight
          </span>
        </div>
      </div>
    );
  }

  return (
    <div className="h-screen w-screen bg-[#09090b] text-[#fafafa] flex overflow-hidden">
      <Sidebar />

      <main className="flex-1 min-w-0 h-full flex overflow-hidden">
        <div className="flex-1 min-w-0 h-full">
          {activeTab === 'command' && <KnightChat />}
          {activeTab === 'agents' && <AgentPanel />}
          {activeTab === 'providers' && <ProvidersView />}
          {activeTab === 'usage' && <UsageDashboard />}
          {activeTab === 'settings' && <SettingsView />}
        </div>

        <BrowserPane />
      </main>
      <CommandPalette />
    </div>
  );
}

export default App;

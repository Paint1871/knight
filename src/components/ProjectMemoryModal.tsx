import { useEffect, useState } from 'react';
import { BookOpen, Check, Loader2, X } from 'lucide-react';
import { readProjectMemory, writeProjectMemory } from '../lib/tauri';
import { useKnightStore } from '../store/knightStore';

interface ProjectMemoryModalProps {
  projectSlug: string;
  onClose: () => void;
}

const STARTER_TEMPLATE = `# Project Memory (${'{slug}'})

## Tech Stack
- e.g. Vanilla JS / Three.js / React + Tailwind CSS

## Architektur & Regeln
- Alle Änderungen sauber testen (z. B. node --check / npm test)
- UI minimalistisch-dunkel halten
`;

export function ProjectMemoryModal({ projectSlug, onClose }: ProjectMemoryModalProps) {
  const { refreshProjects } = useKnightStore();
  const [content, setContent] = useState('');
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    let active = true;
    setLoading(true);
    readProjectMemory(projectSlug)
      .then((text) => {
        if (active) {
          setContent(
            text.trim().length > 0
              ? text
              : STARTER_TEMPLATE.replace('{slug}', projectSlug)
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [projectSlug]);

  const handleSave = async () => {
    setSaving(true);
    try {
      await writeProjectMemory(projectSlug, content);
      await refreshProjects();
      setSaved(true);
      setTimeout(() => {
        setSaved(false);
        onClose();
      }, 450);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-6"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-2xl rounded-2xl bg-[#0e0e12] border border-white/[0.12] flex flex-col overflow-hidden shadow-2xl"
      >
        <div className="px-4 py-3 border-b border-white/[0.08] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <BookOpen className="w-4 h-4 text-zinc-400" />
            <span className="text-[13px] font-medium text-white">
              Projekt-Memory · KNIGHT.md
            </span>
            <span className="text-[11.5px] font-mono text-zinc-500">
              ~/{projectSlug}
            </span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-md text-zinc-500 hover:text-white hover:bg-white/[0.08] transition"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3">
          <p className="text-[12px] text-zinc-400">
            Inhalte in <code className="font-mono text-zinc-200">KNIGHT.md</code> werden
            automatisch an Knight und alle Sub-Agents dieses Projekts mitgegeben. Leer speichern löscht die Datei.
          </p>

          {loading ? (
            <div className="h-64 flex items-center justify-center text-zinc-500 text-[12.5px] gap-2">
              <Loader2 className="w-4 h-4 animate-spin" />
              Lade KNIGHT.md...
            </div>
          ) : (
            <textarea
              value={content}
              onChange={(e) => setContent(e.target.value)}
              rows={13}
              className="w-full rounded-xl bg-[#09090b] border border-white/[0.1] p-3 font-mono text-[12.5px] text-zinc-200 leading-relaxed focus:outline-none focus:border-white/25 resize-y"
              placeholder="# Project Memory..."
            />
          )}

          <div className="flex items-center justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] text-[12px] text-zinc-300 transition"
            >
              Abbrechen
            </button>
            <button
              type="button"
              disabled={loading || saving}
              onClick={handleSave}
              className="px-3.5 py-1.5 rounded-lg bg-white text-black text-[12px] font-medium hover:bg-zinc-200 transition flex items-center gap-1.5"
            >
              {saving ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : saved ? (
                <Check className="w-3.5 h-3.5" />
              ) : null}
              {saved ? 'Gespeichert' : 'Speichern'}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

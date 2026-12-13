import { X } from 'lucide-react';

interface FilePreviewModalProps {
  projectSlug: string;
  relPath: string;
  content: string;
  onClose: () => void;
}

export function FilePreviewModal({
  projectSlug,
  relPath,
  content,
  onClose,
}: FilePreviewModalProps) {
  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-6"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-3xl max-h-[82vh] rounded-xl bg-[#0c0c0e] border border-white/[0.1] shadow-2xl flex flex-col overflow-hidden"
      >
        <div className="h-11 px-4 border-b border-white/[0.08] flex items-center justify-between gap-3 shrink-0">
          <div className="flex items-center gap-2 min-w-0 font-mono text-[12px]">
            <span className="text-white/45 truncate">{projectSlug}/</span>
            <span className="text-white truncate">{relPath}</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1 rounded-md text-zinc-400 hover:text-white hover:bg-white/[0.07] transition"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <pre className="flex-1 overflow-auto p-4 text-[12px] font-mono text-zinc-200 leading-relaxed whitespace-pre-wrap break-words">
          {content}
        </pre>
      </div>
    </div>
  );
}

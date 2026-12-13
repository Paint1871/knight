import React from 'react';

interface MarkdownTextProps {
  content: string;
}

function renderInline(text: string): React.ReactNode[] {
  const nodes: React.ReactNode[] = [];
  const regex = /(`[^`]+`|\*\*[^*]+\*\*|\*[^*]+\*)/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let key = 0;

  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    if (token.startsWith('`') && token.endsWith('`')) {
      nodes.push(
        <code
          key={key++}
          className="px-1.5 py-0.5 rounded bg-white/[0.07] border border-white/[0.08] font-mono text-[12px] text-white"
        >
          {token.slice(1, -1)}
        </code>
      );
    } else if (token.startsWith('**') && token.endsWith('**')) {
      nodes.push(
        <strong key={key++} className="font-semibold text-white">
          {token.slice(2, -2)}
        </strong>
      );
    } else if (token.startsWith('*') && token.endsWith('*')) {
      nodes.push(
        <em key={key++} className="italic text-zinc-100">
          {token.slice(1, -1)}
        </em>
      );
    }
    lastIndex = match.index + token.length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }

  return nodes;
}

function renderProseBlock(block: string, baseKey: string): React.ReactNode[] {
  const lines = block.split('\n');
  const out: React.ReactNode[] = [];
  let listItems: { ordered: boolean; text: string }[] = [];
  let keyIdx = 0;

  const flushList = () => {
    if (listItems.length === 0) return;
    const isOrdered = listItems[0].ordered;
    const Tag = isOrdered ? 'ol' : 'ul';
    out.push(
      <Tag
        key={`${baseKey}-list-${keyIdx++}`}
        className={`pl-5 space-y-1 ${isOrdered ? 'list-decimal' : 'list-disc'} text-zinc-200`}
      >
        {listItems.map((item, idx) => (
          <li key={idx} className="leading-relaxed">
            {renderInline(item.text)}
          </li>
        ))}
      </Tag>
    );
    listItems = [];
  };

  for (const rawLine of lines) {
    const line = rawLine.trimEnd();
    const trimmed = line.trim();

    if (!trimmed) {
      flushList();
      continue;
    }

    const bulletMatch = trimmed.match(/^[-*]\s+(.+)$/);
    const orderedMatch = trimmed.match(/^\d+\.\s+(.+)$/);

    if (bulletMatch) {
      if (listItems.length > 0 && listItems[0].ordered) flushList();
      listItems.push({ ordered: false, text: bulletMatch[1] });
      continue;
    }

    if (orderedMatch) {
      if (listItems.length > 0 && !listItems[0].ordered) flushList();
      listItems.push({ ordered: true, text: orderedMatch[1] });
      continue;
    }

    flushList();

    if (trimmed.startsWith('### ')) {
      out.push(
        <h3
          key={`${baseKey}-h3-${keyIdx++}`}
          className="text-[13.5px] font-semibold text-white pt-1"
        >
          {renderInline(trimmed.slice(4))}
        </h3>
      );
    } else if (trimmed.startsWith('## ')) {
      out.push(
        <h2
          key={`${baseKey}-h2-${keyIdx++}`}
          className="text-[14px] font-semibold text-white pt-1"
        >
          {renderInline(trimmed.slice(3))}
        </h2>
      );
    } else if (trimmed.startsWith('# ')) {
      out.push(
        <h1
          key={`${baseKey}-h1-${keyIdx++}`}
          className="text-[15px] font-semibold text-white pt-1"
        >
          {renderInline(trimmed.slice(2))}
        </h1>
      );
    } else {
      out.push(
        <p key={`${baseKey}-p-${keyIdx++}`} className="leading-relaxed text-zinc-200">
          {renderInline(line)}
        </p>
      );
    }
  }

  flushList();
  return out;
}

export function MarkdownText({ content }: MarkdownTextProps) {
  const segments: { kind: 'text' | 'code'; lang?: string; body: string }[] = [];
  const fenceRegex = /```([^\n]*)\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = fenceRegex.exec(content)) !== null) {
    if (match.index > lastIndex) {
      segments.push({ kind: 'text', body: content.slice(lastIndex, match.index) });
    }
    segments.push({
      kind: 'code',
      lang: match[1].trim(),
      body: match[2].replace(/\n$/, ''),
    });
    lastIndex = match.index + match[0].length;
  }

  if (lastIndex < content.length) {
    segments.push({ kind: 'text', body: content.slice(lastIndex) });
  }

  return (
    <div className="text-[13.5px] space-y-2">
      {segments.map((seg, idx) =>
        seg.kind === 'code' ? (
          <pre
            key={idx}
            className="p-3 rounded-xl bg-[#0c0c0f] border border-white/[0.08] overflow-x-auto text-[12px] font-mono text-zinc-200 leading-relaxed"
          >
            {seg.lang && (
              <div className="text-[10.5px] uppercase tracking-[0.06em] text-white/35 mb-1.5">
                {seg.lang}
              </div>
            )}
            <code>{seg.body}</code>
          </pre>
        ) : (
          <div key={idx} className="space-y-1.5">
            {renderProseBlock(seg.body, `seg-${idx}`)}
          </div>
        )
      )}
    </div>
  );
}

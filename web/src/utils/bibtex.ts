export interface BibEntry {
  type: string;
  key: string;
  title: string;
  author: string;
  year: string;
  venue: string;
  doi?: string;
  filePath: string;
}

function readBalancedBraces(src: string, start: number): { value: string; end: number } {
  let depth = 1;
  let i = start + 1;
  while (i < src.length && depth > 0) {
    if (src[i] === '\\' && i + 1 < src.length) {
      i += 2;
      continue;
    }
    if (src[i] === '{') depth++;
    else if (src[i] === '}') depth--;
    i++;
  }
  return { value: src.slice(start + 1, Math.max(start + 1, i - 1)), end: i };
}

function parseFields(body: string): Record<string, string> {
  const fields: Record<string, string> = {};
  let i = 0;
  while (i < body.length) {
    while (i < body.length && /[\s,]/.test(body[i])) i++;
    if (i >= body.length) break;
    const nameMatch = body.slice(i).match(/^([a-zA-Z_][a-zA-Z0-9_-]*)\s*=\s*/);
    if (!nameMatch) {
      i++;
      continue;
    }
    const fieldName = nameMatch[1].toLowerCase();
    i += nameMatch[0].length;

    let value = '';
    if (body[i] === '{') {
      const res = readBalancedBraces(body, i);
      value = res.value;
      i = res.end;
    } else if (body[i] === '"') {
      let j = i + 1;
      while (j < body.length) {
        if (body[j] === '\\' && j + 1 < body.length) {
          j += 2;
          continue;
        }
        if (body[j] === '"') break;
        j++;
      }
      value = body.slice(i + 1, j);
      i = j + 1;
    } else {
      let j = i;
      while (j < body.length && body[j] !== ',' && body[j] !== '}') j++;
      value = body.slice(i, j).trim();
      i = j;
    }

    fields[fieldName] = value.replace(/\s+/g, ' ').replace(/[{}]/g, '').trim();
  }
  return fields;
}

export function parseBibTex(content: string, filePath: string): BibEntry[] {
  const entries: BibEntry[] = [];
  let i = 0;
  while (i < content.length) {
    const atIdx = content.indexOf('@', i);
    if (atIdx === -1) break;
    const headerMatch = content.slice(atIdx).match(/^@([a-zA-Z]+)\s*\{/);
    if (!headerMatch) {
      i = atIdx + 1;
      continue;
    }
    const entryType = headerMatch[1].toLowerCase();
    const braceStart = atIdx + headerMatch[0].length - 1;
    const { value: inner, end } = readBalancedBraces(content, braceStart);
    i = end;

    if (entryType === 'comment' || entryType === 'preamble' || entryType === 'string') {
      continue;
    }

    const commaIdx = inner.indexOf(',');
    if (commaIdx === -1) continue;
    const key = inner.slice(0, commaIdx).trim();
    if (!key) continue;

    const fields = parseFields(inner.slice(commaIdx + 1));
    entries.push({
      type: entryType,
      key,
      title: fields.title || '(Untitled)',
      author: fields.author || fields.editor || '',
      year: fields.year || '',
      venue: fields.journal || fields.booktitle || fields.publisher || fields.school || '',
      doi: fields.doi || undefined,
      filePath,
    });
  }
  return entries;
}

export function formatBibTexEntry(entry: Omit<BibEntry, 'filePath'>): string {
  const cleanKey = entry.key.trim().replace(/\s+/g, '_') || 'ref_new';
  const venueField =
    entry.type === 'inproceedings'
      ? 'booktitle'
      : entry.type === 'book'
        ? 'publisher'
        : 'journal';

  const lines = [`@${entry.type}{${cleanKey},`];
  if (entry.author.trim()) lines.push(`  author    = {${entry.author.trim()}},`);
  if (entry.title.trim()) lines.push(`  title     = {${entry.title.trim()}},`);
  if (entry.venue.trim()) lines.push(`  ${venueField.padEnd(9)} = {${entry.venue.trim()}},`);
  if (entry.year.trim()) lines.push(`  year      = {${entry.year.trim()}},`);
  if (entry.doi?.trim()) lines.push(`  doi       = {${entry.doi.trim()}},`);
  lines.push('}');
  return lines.join('\n');
}

function makeCiteKey(author: string, year: string, title: string): string {
  const firstAuthor = (author.split(',')[0] || author.split(' ').pop() || 'ref')
    .replace(/[^a-zA-Z0-9]/g, '')
    .toLowerCase();
  const word = (title.match(/[a-zA-Z]{4,}/)?.[0] || '').toLowerCase();
  const yr = year.replace(/[^0-9]/g, '').slice(0, 4);
  return `${firstAuthor || 'ref'}${yr}${word}`;
}

export async function fetchBibFromDoi(doiInput: string): Promise<{
  entry: Omit<BibEntry, 'filePath'>;
  bibtex: string;
}> {
  const cleanDoi = doiInput
    .trim()
    .replace(/^https?:\/\/(?:dx\.)?doi\.org\//i, '')
    .replace(/^doi:\s*/i, '');
  if (!cleanDoi) {
    throw new Error('Enter a valid DOI (e.g. 10.1145/3292500.3330701)');
  }

  const res = await fetch(`https://api.crossref.org/works/${encodeURIComponent(cleanDoi)}`);
  if (!res.ok) {
    throw new Error(`Crossref lookup failed (${res.status})`);
  }
  const data = (await res.json()) as {
    message?: {
      type?: string;
      title?: string[];
      author?: Array<{ given?: string; family?: string }>;
      'container-title'?: string[];
      publisher?: string;
      issued?: { 'date-parts'?: number[][] };
      DOI?: string;
    };
  };
  const msg = data.message;
  if (!msg) throw new Error('No metadata returned for this DOI');

  const title = (msg.title?.[0] ?? 'Untitled').trim();
  const authors = (msg.author ?? [])
    .map((a) => [a.given, a.family].filter(Boolean).join(' '))
    .filter(Boolean)
    .join(' and ');
  const year = String(msg.issued?.['date-parts']?.[0]?.[0] ?? '');
  const venue = (msg['container-title']?.[0] ?? msg.publisher ?? '').trim();
  const crType = (msg.type ?? '').toLowerCase();
  const type = crType.includes('proceedings')
    ? 'inproceedings'
    : crType.includes('book')
      ? 'book'
      : 'article';
  const key = makeCiteKey(msg.author?.[0]?.family ?? authors, year, title);

  const entry: Omit<BibEntry, 'filePath'> = {
    type,
    key,
    title,
    author: authors,
    year,
    venue,
    doi: msg.DOI ?? cleanDoi,
  };
  return { entry, bibtex: formatBibTexEntry(entry) };
}

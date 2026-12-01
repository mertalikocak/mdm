export type DownloadCategoryLabel =
  | 'Video'
  | 'Sıkıştırılmış'
  | 'Programlar'
  | 'Belgeler'
  | 'Müzik'
  | 'Genel';

const COMPRESSED_EXTS = new Set([
  'zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'tgz', 'tbz2', 'txz', 'zst', 'iso', 'img', 'dmg', 'cab', 'ace',
]);

const PROGRAM_EXTS = new Set([
  'exe', 'msi', 'msix', 'appx', 'appinstaller', 'apk', 'deb', 'rpm', 'pkg', 'bat', 'cmd', 'ps1', 'jar',
]);

const DOCUMENT_EXTS = new Set([
  'pdf', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'txt', 'rtf', 'odt', 'ods', 'odp', 'csv', 'epub', 'md',
]);

const VIDEO_EXTS = new Set([
  'mp4', 'mkv', 'avi', 'webm', 'mov', 'wmv', 'flv', 'm4v', 'ts', '3gp', 'mpeg', 'mpg',
]);

const AUDIO_EXTS = new Set([
  'mp3', 'flac', 'wav', 'aac', 'ogg', 'm4a', 'opus', 'wma', 'alac', 'aiff',
]);

function extractExtFromName(name?: string | null): string | null {
  if (!name) return null;
  const clean = name.split('?')[0].split('#')[0].trim();
  const leaf = clean.split('/').pop()?.split('\\').pop() || clean;
  const dot = leaf.lastIndexOf('.');
  if (dot <= 0 || dot === leaf.length - 1) return null;
  return leaf.slice(dot + 1).toLowerCase();
}

export function mapBackendCategoryToLabel(backendCat?: string | null): DownloadCategoryLabel {
  switch ((backendCat || '').toLowerCase()) {
    case 'compressed':
      return 'Sıkıştırılmış';
    case 'program':
      return 'Programlar';
    case 'document':
      return 'Belgeler';
    case 'video':
      return 'Video';
    case 'audio':
      return 'Müzik';
    default:
      return 'Genel';
  }
}

export function detectCategoryFromFilenameOrUrl(
  filename?: string | null,
  rawUrl?: string | null,
  mimeType?: string | null
): DownloadCategoryLabel {
  const candidates: (string | null)[] = [extractExtFromName(filename)];
  if (rawUrl) {
    try {
      const u = new URL(rawUrl.trim());
      candidates.push(extractExtFromName(u.pathname));
    } catch {
      candidates.push(extractExtFromName(rawUrl));
    }
  }

  for (const ext of candidates) {
    if (!ext) continue;
    if (COMPRESSED_EXTS.has(ext)) return 'Sıkıştırılmış';
    if (PROGRAM_EXTS.has(ext)) return 'Programlar';
    if (DOCUMENT_EXTS.has(ext)) return 'Belgeler';
    if (VIDEO_EXTS.has(ext)) return 'Video';
    if (AUDIO_EXTS.has(ext)) return 'Müzik';
  }

  const mime = (mimeType || '').split(';')[0].trim().toLowerCase();
  if (mime) {
    if (mime.startsWith('video/')) return 'Video';
    if (mime.startsWith('audio/')) return 'Müzik';
    if (
      mime.includes('zip') ||
      mime.includes('rar') ||
      mime.includes('7z') ||
      mime.includes('tar') ||
      mime.includes('gzip') ||
      mime.includes('bzip') ||
      mime.includes('iso9660')
    ) {
      return 'Sıkıştırılmış';
    }
    if (
      mime.includes('msdownload') ||
      mime.includes('x-msi') ||
      mime.includes('android.package-archive')
    ) {
      return 'Programlar';
    }
    if (
      mime === 'application/pdf' ||
      mime.includes('msword') ||
      mime.includes('officedocument') ||
      mime.startsWith('text/plain')
    ) {
      return 'Belgeler';
    }
  }

  return 'Genel';
}

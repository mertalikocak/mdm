const VIDEO_PLATFORM_DOMAINS = [
  'youtube.com',
  'youtu.be',
  'vimeo.com',
  'dailymotion.com',
  'tiktok.com',
  'twitter.com',
  'x.com',
];

const NON_VIDEO_FILE_EXT_RE =
  /\.(zip|rar|7z|tar|gz|bz2|xz|tgz|iso|img|exe|msi|apk|dmg|pkg|deb|rpm|pdf|doc|docx|xls|xlsx|ppt|pptx|txt|csv|json|xml|bin|torrent|dll)(\?|$|#)/i;

const NON_VIDEO_MIME_RE =
  /^application\/(zip|x-zip-compressed|x-rar-compressed|x-7z-compressed|x-tar|gzip|x-gzip|x-bzip2|x-xz|x-msdownload|x-msi|vnd\.android\.package-archive|pdf|msword|vnd\.openxmlformats-officedocument)/i;

export function isNonVideoFileTarget(
  rawUrl?: string | null,
  filename?: string | null,
  mimeType?: string | null
): boolean {
  if (mimeType && NON_VIDEO_MIME_RE.test(mimeType.trim())) {
    return true;
  }
  if (filename && NON_VIDEO_FILE_EXT_RE.test(filename.trim())) {
    return true;
  }
  if (rawUrl) {
    try {
      const parsed = new URL(rawUrl.trim());
      if (NON_VIDEO_FILE_EXT_RE.test(parsed.pathname)) {
        return true;
      }
    } catch {
      if (NON_VIDEO_FILE_EXT_RE.test(rawUrl.trim())) {
        return true;
      }
    }
  }
  return false;
}

export function isKnownVideoPlatformUrl(
  rawUrl?: string | null,
  filename?: string | null,
  mimeType?: string | null
): boolean {
  if (!rawUrl) return false;
  if (isNonVideoFileTarget(rawUrl, filename, mimeType)) {
    return false;
  }
  try {
    const hostname = new URL(rawUrl.trim()).hostname.toLowerCase();
    return VIDEO_PLATFORM_DOMAINS.some(
      (domain) => hostname === domain || hostname.endsWith(`.${domain}`)
    );
  } catch {
    return false;
  }
}

// Exclude the whole field so a multi-word value cannot leak through a partial replacement.
const sensitive = /(?:\.ssh[\\/]|ssh-(?:rsa|ed25519)\s|sha256:[a-z0-9+/]{20}|-----begin .*key|\b(?:authorization|bearer|password|passwd|secret|token|api[-_]?key|access[-_]?token|cookie)\s*[:=\s]|[a-z][a-z\d+.-]*:\/\/|\S+:\S+@|\bid_(?:rsa|ed25519|ecdsa|dsa)\b|\p{Cc}|\p{Cf})/iu;

export function reportText(value: string): string {
  return sensitive.test(value) ? '[redacted]' : value;
}

export function reportMetadata(value: unknown): unknown {
  if (typeof value === 'string') return reportText(value);
  if (Array.isArray(value)) return value.map(reportMetadata);
  if (!value || typeof value !== 'object') return value;
  const fields = new Set(['schemaVersion', 'hosts', 'groups', 'id', 'name', 'address', 'username', 'port', 'memberIds']);
  return Object.fromEntries(Object.entries(value).filter(([key]) => fields.has(key))
    .map(([key, item]) => [key, reportMetadata(item)]));
}

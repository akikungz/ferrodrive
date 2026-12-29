export async function readDroppedEntries(
  dataTransfer: DataTransfer
): Promise<Array<{ file: File; relativePath?: string }>> {
  const results: Array<{ file: File; relativePath?: string }> = [];

  const readEntry = async (entry: FileSystemEntry, prefix = ''): Promise<void> => {
    if (entry.isFile) {
      const fileEntry = entry as FileSystemFileEntry;
      const file = await new Promise<File>((resolve, reject) => fileEntry.file(resolve, reject));
      results.push({
        file,
        relativePath: prefix ? `${prefix}/${file.name}` : undefined,
      });
    } else if (entry.isDirectory) {
      const dirEntry = entry as FileSystemDirectoryEntry;
      const reader = dirEntry.createReader();
      const nextPrefix = prefix ? `${prefix}/${entry.name}` : entry.name;
      while (true) {
        const entries = await new Promise<FileSystemEntry[]>((resolve, reject) =>
          reader.readEntries(resolve, reject)
        );
        if (entries.length === 0) break;
        for (const child of entries) {
          await readEntry(child, nextPrefix);
        }
      }
    }
  };

  const items = Array.from(dataTransfer.items || []);
  const entries = items
    .map((item) => item.webkitGetAsEntry?.())
    .filter((e): e is FileSystemEntry => e != null);

  if (entries.length > 0) {
    for (const entry of entries) {
      await readEntry(entry);
    }
    return results;
  }

  for (const file of Array.from(dataTransfer.files || [])) {
    results.push({ file });
  }
  return results;
}

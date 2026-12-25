import {
  File,
  FileArchive,
  FileAudio,
  FileCode2,
  FileImage,
  FileText,
  FileVideo,
  Folder,
} from 'lucide-react';
import type { FileCategory } from '../types';

interface FileIconProps {
  category: FileCategory;
  extension?: string;
  className?: string;
}

const CODE_EXTS = new Set([
  'js', 'ts', 'tsx', 'jsx', 'rs', 'go', 'py', 'java', 'c', 'cpp', 'h', 'hpp',
  'json', 'yaml', 'yml', 'toml', 'xml', 'html', 'css', 'scss', 'sh', 'bash',
  'sql', 'env', 'ini', 'conf', 'dockerfile',
]);

export function FileIcon({ category, extension = '', className = 'w-5 h-5' }: FileIconProps) {
  const ext = extension.toLowerCase();
  switch (category) {
    case 'folder':
      return <Folder className={`${className} text-blue-500 fill-blue-500/15`} />;
    case 'image':
      return <FileImage className={`${className} text-emerald-500`} />;
    case 'video':
      return <FileVideo className={`${className} text-purple-500`} />;
    case 'audio':
      return <FileAudio className={`${className} text-pink-500`} />;
    case 'pdf':
      return <FileText className={`${className} text-red-500`} />;
    case 'text':
      if (CODE_EXTS.has(ext)) {
        return <FileCode2 className={`${className} text-amber-500`} />;
      }
      return <FileText className={`${className} text-sky-500`} />;
    case 'archive':
      return <FileArchive className={`${className} text-orange-500`} />;
    default:
      return <File className={`${className} text-zinc-400 dark:text-zinc-500`} />;
  }
}

// 跨平台（Windows 反斜杠 / POSIX 斜杠）的简单路径拼接工具。
// 只用于 UI 展示与默认日志目录推导，不做文件系统访问。

export function directoryName(path: string): string {
  const index = Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/'));
  return index > 0 ? path.slice(0, index) : '';
}

export function joinDirectory(directory: string, child: string): string {
  if (directory === '') {
    return child;
  }
  const separator = directory.includes('\\') ? '\\' : '/';
  return directory.endsWith(separator) ? `${directory}${child}` : `${directory}${separator}${child}`;
}

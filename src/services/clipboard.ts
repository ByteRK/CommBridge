// 复制文本到剪贴板：优先用异步剪贴板 API，失败时退回临时 textarea + execCommand。
// 桌面窗口里没有"打开外部浏览器"的可靠通道，所以仓库地址以文本形式展示，
// 点击只负责复制，由用户自己粘到浏览器。

export async function copyToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // 继续走降级路径
  }

  try {
    const field = document.createElement('textarea');
    field.value = text;
    field.setAttribute('readonly', '');
    field.style.position = 'fixed';
    field.style.top = '-1000px';
    field.style.opacity = '0';
    document.body.appendChild(field);
    field.select();
    const copied = document.execCommand('copy');
    document.body.removeChild(field);
    return copied;
  } catch {
    return false;
  }
}

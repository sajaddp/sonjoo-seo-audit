const recipient = document.getElementById('recipient');
const copyWallet = document.getElementById('copy-wallet');
const copyStatus = document.getElementById('copy-status');

copyWallet.addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(recipient.textContent.trim());
    copyStatus.textContent = 'Wallet address copied.';
  } catch {
    const selection = window.getSelection();
    if (selection) {
      const range = document.createRange();
      range.selectNodeContents(recipient);
      selection.removeAllRanges();
      selection.addRange(range);
      copyStatus.textContent = 'Use your browser to copy the selected address.';
    } else {
      copyStatus.textContent = 'Select the address and copy it in your browser.';
    }
  }
});

copyWallet.hidden = false;

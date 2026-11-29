const copyStatuses = document.querySelectorAll('.donation-status');

for (const wallet of document.querySelectorAll('[data-donation-wallet]')) {
  const recipient = wallet.querySelector('code');
  const copyWallet = wallet.querySelector('button');
  const copyStatus = wallet.querySelector('.donation-status');

  copyWallet.addEventListener('click', async () => {
    for (const status of copyStatuses) status.textContent = '';
    try {
      await navigator.clipboard.writeText(recipient.textContent.trim());
      copyStatus.textContent = `${wallet.dataset.donationWallet} address copied.`;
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
}

const recipient = document.getElementById('recipient');
const copyWallet = document.getElementById('copy-wallet');
const copyStatus = document.getElementById('copy-status');
const walletDonation = document.getElementById('wallet-donation');
const presets = walletDonation.querySelector('.donation-presets');
const custom = document.getElementById('donation-custom');
const amount = document.getElementById('donation-amount');
const amountError = document.getElementById('amount-error');
const copyAmount = document.getElementById('copy-amount');
const walletStatus = document.getElementById('wallet-status');
const recipientAddress = recipient.textContent.trim();
const unitsPerUsdt = 1_000_000n;
const maxTransferUnits = (1n << 256n) - 1n;
const maxTransferDigits = maxTransferUnits.toString().length;

copyWallet.addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(recipientAddress);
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

function donationUnits() {
  amount.setCustomValidity('');
  const value = amount.value.trim()
    .replace(/[٠-٩]/g, (digit) => '٠١٢٣٤٥٦٧٨٩'.indexOf(digit))
    .replace(/[۰-۹]/g, (digit) => '۰۱۲۳۴۵۶۷۸۹'.indexOf(digit))
    .replace(/[,٫]/g, '.');
  if (!value) {
    amount.setCustomValidity('Enter a USDT amount.');
    return null;
  }
  if (!/^(?:[0-9]+(?:\.[0-9]{1,6})?|\.[0-9]{1,6})$/.test(value)) {
    amount.setCustomValidity('Enter a USDT amount with up to six decimal places.');
    return null;
  }
  const [whole, fraction = ''] = value.split('.');
  const digits = `${whole}${fraction.padEnd(6, '0')}`.replace(/^0+/, '');
  if (!digits) {
    amount.setCustomValidity('Enter a positive USDT amount.');
    return null;
  }
  // Check the representation before conversion so pasted input cannot cause unbounded BigInt work.
  const units = digits.length <= maxTransferDigits ? BigInt(digits) : null;
  if (units === null || units > maxTransferUnits) {
    amount.setCustomValidity('This amount exceeds the ERC-20 limit for a single transfer.');
    return null;
  }
  return units;
}

function refreshAmount() {
  amount.removeAttribute('aria-invalid');
  amountError.textContent = '';
  walletStatus.textContent = '';
  donationUnits();
}

presets.addEventListener('change', (event) => {
  amount.value = event.target === custom ? '' : event.target.value;
  refreshAmount();
});
amount.addEventListener('input', () => {
  custom.checked = true;
  refreshAmount();
});
amount.addEventListener('invalid', (event) => {
  event.preventDefault();
  amount.setAttribute('aria-invalid', 'true');
  amountError.textContent = amount.validationMessage;
  amount.focus();
});
copyAmount.addEventListener('click', async () => {
  const units = donationUnits();
  if (units === null) {
    amount.reportValidity();
    return;
  }
  const whole = units / unitsPerUsdt;
  const fraction = (units % unitsPerUsdt).toString().padStart(6, '0').replace(/0+$/, '');
  try {
    await navigator.clipboard.writeText(fraction ? `${whole}.${fraction}` : `${whole}`);
    walletStatus.textContent = 'Donation amount copied.';
  } catch {
    amount.focus();
    amount.select();
    walletStatus.textContent = 'Use your browser to copy the selected amount.';
  }
});
walletDonation.addEventListener('submit', (event) => {
  event.preventDefault();
  const units = donationUnits();
  if (units === null) {
    amount.reportValidity();
    return;
  }
  const { tokenContract, chainId } = walletDonation.dataset;
  walletStatus.textContent = 'If your wallet did not open, follow the manual transfer instructions below.';
  const uri = `ethereum:pay-${tokenContract}@${chainId}/transfer?address=${recipientAddress}&uint256=${units}`;
  window.open(uri, '_blank', 'noopener,noreferrer');
});

refreshAmount();
copyWallet.hidden = false;
walletDonation.hidden = false;

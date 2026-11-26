const recipient = document.getElementById('recipient');
const copyWallet = document.getElementById('copy-wallet');
const copyStatus = document.getElementById('copy-status');
const walletPayment = document.getElementById('wallet-payment');
const purpose = document.getElementById('payment-purpose');
const paymentRange = document.getElementById('payment-range');
const amount = document.getElementById('payment-amount');
const recipientAddress = recipient.textContent.trim();
const unitsPerUsdt = 1_000_000n;
const maxTransferUnits = (1n << 256n) - 1n;

copyWallet.addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(recipientAddress);
    copyStatus.textContent = 'Wallet address copied.';
  } catch {
    const range = document.createRange();
    range.selectNodeContents(recipient);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    copyStatus.textContent = 'Use your browser to copy the selected address.';
  }
});

function paymentUnits() {
  amount.setCustomValidity('');
  const value = amount.value.trim().replace(',', '.');
  if (!value) {
    if (amount.value) amount.setCustomValidity('Enter a USDT amount.');
    return null;
  }
  if (!/^(?:[0-9]+(?:\.[0-9]{1,6})?|\.[0-9]{1,6})$/.test(value)) {
    amount.setCustomValidity('Enter a USDT amount with up to six decimal places.');
    return null;
  }
  const [whole, fraction = ''] = value.split('.');
  const units = BigInt(whole || '0') * unitsPerUsdt + BigInt(fraction.padEnd(6, '0'));
  if (purpose.value === 'project' && (units < 5n * unitsPerUsdt || units > 100n * unitsPerUsdt)) {
    amount.setCustomValidity('Enter an amount from 5 to 100 USDT for a business project.');
    return null;
  }
  if (units === 0n || units > maxTransferUnits) {
    amount.setCustomValidity('Enter a positive amount that fits one USDT transfer.');
    return null;
  }
  return units;
}

function updatePurpose() {
  const isProject = purpose.value === 'project';
  amount.placeholder = isProject ? '5–100' : 'Any amount';
  paymentRange.textContent = isProject
    ? 'Choose 5 to 100 USDT for this project.'
    : 'Choose any amount of USDT to donate.';
  paymentUnits();
}

purpose.addEventListener('change', updatePurpose);
amount.addEventListener('input', paymentUnits);
walletPayment.addEventListener('submit', (event) => {
  event.preventDefault();
  const units = paymentUnits();
  if (units === null) {
    amount.reportValidity();
    return;
  }
  const { tokenContract, chainId } = walletPayment.dataset;
  window.location.href = `ethereum:pay-${tokenContract}@${chainId}/transfer?address=${recipientAddress}&uint256=${units}`;
});

updatePurpose();
copyWallet.hidden = false;
walletPayment.hidden = false;

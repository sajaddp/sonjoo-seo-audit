import { api } from '../../../workbench/core.js';
import { t } from '../../../workbench/locale.js';

export const presets = [
  ['Search intent', 'What is the visitor most likely trying to do?'],
  ['Directness', 'How directly does the page answer the visitor’s question?'],
  ['Specificity', 'Which concrete details make the content useful or too vague?'],
  ['Next action', 'Is the next action clear and relevant to the visitor?'],
];
export const providers = {
  ollama: ['Ollama', 'https://ollama.com/download'],
  lmstudio: ['LM Studio'],
  chatgpt: ['ChatGPT'],
  openai: ['OpenAI', 'https://platform.openai.com/api-keys', 'https://openai.com/api/pricing/'],
  gemini: ['Gemini', 'https://aistudio.google.com/apikey', 'https://ai.google.dev/gemini-api/docs/pricing'],
  anthropic: ['Claude (Anthropic)', 'https://console.anthropic.com/settings/keys', 'https://www.anthropic.com/pricing'],
};
export const lmHelp = 'Run the review on this computer without an API key. In LM Studio, load a text model and start the local server in Developer on port 1234. Only loaded text models appear here.';
export const planHelp = 'Reviews use your ChatGPT plan allowance. No API key is needed. The token budget is an estimate.';
export const accountName = index => index === null ? t('ChatGPT access token') : t('ChatGPT account {number}', { number: index + 1 });

export function providerLabel(value) {
  return value === 'ollama' ? t('Ollama on this computer') : value === 'chatgpt' ? 'ChatGPT / OpenAI'
    : value === 'openai' ? 'OpenAI API' : providers[value][0];
}

export function setupRequest(action, data, signal) {
  return api('/api/measurements', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ action, ...data }), signal,
  });
}

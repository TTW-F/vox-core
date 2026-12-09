import { beforeEach, describe, expect, it } from 'vitest';
import { dismissToast, pushToast, toastLifetime, toastStore } from './toast-store';

beforeEach(() => {
  toastStore.set({ items: [] });
});

describe('toast-store', () => {
  it('caps the floating board at two cards', () => {
    pushToast({ tone: 'info', title: '一' });
    pushToast({ tone: 'info', title: '二' });
    pushToast({ tone: 'info', title: '三' });
    expect(toastStore.get().items).toHaveLength(2);
  });

  it('never lets confirmations push failures off the board', () => {
    pushToast({ tone: 'danger', title: '故障 A' });
    pushToast({ tone: 'danger', title: '故障 B' });
    pushToast({ tone: 'ok', title: '成功 C' });
    expect(toastStore.get().items.map((item) => item.title)).toEqual(['故障 A', '故障 B']);
  });

  it('drops the oldest weakest card when a failure needs the slot', () => {
    pushToast({ tone: 'ok', title: '成功 A' });
    pushToast({ tone: 'ok', title: '成功 B' });
    pushToast({ tone: 'danger', title: '故障 C' });
    expect(toastStore.get().items.map((item) => item.title)).toEqual(['成功 B', '故障 C']);
  });

  it('does not repeat the same line twice within two seconds', () => {
    pushToast({ tone: 'danger', title: '变声引擎没有响应', description: '点「重试」重新连接。' });
    pushToast({ tone: 'danger', title: '变声引擎没有响应', description: '点「重试」重新连接。' });
    expect(toastStore.get().items).toHaveLength(1);
  });

  it('keeps failures readable longer than confirmations', () => {
    expect(toastLifetime('danger')).toBe(5000);
    expect(toastLifetime('warn')).toBe(5000);
    expect(toastLifetime('ok')).toBe(3000);
    expect(toastLifetime('info')).toBe(3000);
  });

  it('dismisses a card by id', () => {
    pushToast({ tone: 'info', title: '可关闭' });
    const id = toastStore.get().items[0]?.id;
    expect(id).toBeDefined();
    if (id !== undefined) dismissToast(id);
    expect(toastStore.get().items).toHaveLength(0);
  });
});

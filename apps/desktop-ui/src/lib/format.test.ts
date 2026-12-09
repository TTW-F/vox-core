import { describe, expect, it } from 'vitest';
import { clamp, dbToMeterScale, formatSigned, hotkeyFromEvent, rmsToDb } from './format';
import { voiceFingerprint } from './fingerprint';

describe('meter maths', () => {
  it('maps silence and full scale to the ends of the meter', () => {
    expect(rmsToDb(0)).toBe(-90);
    expect(dbToMeterScale(-90)).toBe(0);
    expect(dbToMeterScale(0)).toBe(1);
  });

  it('keeps speech audible on a -60 dB floor', () => {
    expect(dbToMeterScale(-30)).toBeCloseTo(0.5, 5);
    expect(dbToMeterScale(-20)).toBeGreaterThan(0.6);
  });

  it('never exceeds the track', () => {
    expect(dbToMeterScale(12)).toBe(1);
    expect(dbToMeterScale(-120)).toBe(0);
  });
});

describe('formatSigned', () => {
  it('signs positive values and keeps the unit', () => {
    expect(formatSigned(3, 1, 'dB')).toBe('+3.0 dB');
    expect(formatSigned(-2.5, 1, 'dB')).toBe('-2.5 dB');
  });

  it('renders values that round to zero without a sign', () => {
    expect(formatSigned(-0.02, 1, 'dB')).toBe('0.0 dB');
    expect(formatSigned(0, 1, '半音')).toBe('0.0 半音');
  });
});

describe('hotkeyFromEvent', () => {
  const base = { key: 'v', code: 'KeyV', ctrlKey: false, altKey: false, shiftKey: false, metaKey: false };

  it('requires at least one modifier', () => {
    expect(hotkeyFromEvent(base)).toBeNull();
  });

  it('ignores bare modifier presses', () => {
    expect(hotkeyFromEvent({ ...base, key: 'Control', code: 'ControlLeft', ctrlKey: true })).toBeNull();
  });

  it('builds accelerators in a stable modifier order', () => {
    expect(hotkeyFromEvent({ ...base, ctrlKey: true, altKey: true })).toBe('Ctrl+Alt+V');
    expect(hotkeyFromEvent({ ...base, key: '1', code: 'Digit1', ctrlKey: true, shiftKey: true })).toBe(
      'Ctrl+Shift+1',
    );
  });

  it('rejects keys that would steal typing from the game', () => {
    expect(hotkeyFromEvent({ ...base, key: 'a', code: 'KeyA', ctrlKey: true })).toBe('Ctrl+A');
    expect(hotkeyFromEvent({ ...base, key: 'Unidentified', code: 'Unidentified', ctrlKey: true })).toBeNull();
  });
});

describe('voiceFingerprint', () => {
  it('is deterministic per voice id', () => {
    expect(voiceFingerprint('tactical-female-01', 16)).toEqual(voiceFingerprint('tactical-female-01', 16));
  });

  it('separates different voices', () => {
    expect(voiceFingerprint('a', 16)).not.toEqual(voiceFingerprint('b', 16));
  });

  it('stays inside the drawable band', () => {
    for (const value of voiceFingerprint('radio-operator-03', 32)) {
      expect(value).toBeGreaterThanOrEqual(0.12);
      expect(value).toBeLessThanOrEqual(1);
      expect(clamp(value, 0, 1)).toBe(value);
    }
  });
});

import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Modal } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import type { VoiceAsset } from '@/ipc/protocol';
import { runCommand } from '@/store/engine-actions';
import { pushToast } from '@/store/toast-store';

export interface RenameVoiceDialogProps {
  voice: VoiceAsset | null;
  onClose: () => void;
}

export function RenameVoiceDialog({ voice, onClose }: RenameVoiceDialogProps) {
  const [name, setName] = useState('');

  useEffect(() => {
    setName(voice?.display_name ?? '');
  }, [voice]);

  const submit = async () => {
    if (voice === null) return;
    const trimmed = name.trim();
    if (trimmed === '' || trimmed === voice.display_name) {
      onClose();
      return;
    }
    const ok = await runCommand({ op: 'RenameVoice', voice_id: voice.voice_id, display_name: trimmed });
    if (ok) pushToast({ tone: 'ok', title: '已重命名', description: trimmed });
    onClose();
  };

  return (
    <Modal
      open={voice !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title="重命名音色"
      width="sm"
      footer={
        <>
          <Button variant="secondary" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" onClick={() => void submit()} className="w-[72px]">
            保存
          </Button>
        </>
      }
    >
      <Input
        value={name}
        onChange={(event) => setName(event.target.value)}
        maxLength={24}
        autoFocus
        aria-label="音色名称"
        onKeyDown={(event) => {
          if (event.key === 'Enter') void submit();
        }}
      />
    </Modal>
  );
}

import { useEffect, useRef, useState } from 'react';
import { FolderOpen } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Modal } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { pickReferenceAudio } from '@/ipc/client';
import { runCommand } from '@/store/engine-actions';
import { pushToast } from '@/store/toast-store';

const AUDIO_EXTENSIONS = ['.wav', '.mp3', '.flac', '.m4a', '.ogg'];

export interface ImportVoiceDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

export function ImportVoiceDialog({ open, onOpenChange }: ImportVoiceDialogProps) {
  const [name, setName] = useState('');
  const [sourcePath, setSourcePath] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setName('');
    setSourcePath('');
    setError(null);
    setBusy(false);
  }, [open]);

  const browse = async () => {
    const picked = await pickReferenceAudio();
    if (picked !== null) {
      setSourcePath(picked);
      setError(null);
      return;
    }
    fileRef.current?.click();
  };

  const submit = async () => {
    const trimmedName = name.trim();
    if (trimmedName === '') {
      setError('给音色起个名字');
      return;
    }
    if (sourcePath.trim() === '') {
      setError('选择一段 3–10 秒的干净人声');
      return;
    }
    if (!AUDIO_EXTENSIONS.some((extension) => sourcePath.toLowerCase().endsWith(extension))) {
      setError('只支持 wav / mp3 / flac / m4a / ogg');
      return;
    }
    setBusy(true);
    const ok = await runCommand({
      op: 'ImportVoice',
      display_name: trimmedName,
      source_path: sourcePath.trim(),
      model_kind: 'MeanVc2',
    });
    setBusy(false);
    if (ok) {
      pushToast({ tone: 'ok', title: `已创建音色「${trimmedName}」`, description: '提取完成，可直接点击启用' });
      onOpenChange(false);
    }
  };

  return (
    <Modal
      open={open}
      onOpenChange={onOpenChange}
      title="导入参考音频"
      description="3–10 秒干净人声即可提取音色，全程在本机完成"
      footer={
        <>
          <Button variant="secondary" disabled={busy} onClick={() => onOpenChange(false)}>
            取消
          </Button>
          <Button variant="primary" disabled={busy} onClick={() => void submit()} className="w-[112px]">
            {busy ? '提取中…' : '提取音色'}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <label className="flex flex-col gap-1">
          <span className="text-[12px] font-medium text-ink-2">音色名称</span>
          <Input
            value={name}
            onChange={(event) => {
              setName(event.target.value);
              setError(null);
            }}
            placeholder="例如：战术女声"
            maxLength={24}
            autoFocus
          />
        </label>

        <label className="flex flex-col gap-1">
          <span className="text-[12px] font-medium text-ink-2">参考音频</span>
          <div className="flex items-center gap-2">
            <Input
              value={sourcePath}
              onChange={(event) => {
                setSourcePath(event.target.value);
                setError(null);
              }}
              placeholder="C:\录音\reference.wav"
              className="font-mono text-[12px]"
            />
            <Button variant="secondary" onClick={() => void browse()}>
              <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.75} />
              浏览
            </Button>
          </div>
          <input
            ref={fileRef}
            type="file"
            accept="audio/*"
            className="hidden"
            onChange={(event) => {
              const file = event.target.files?.[0];
              if (file !== undefined) {
                setSourcePath(file.name);
                setError(null);
              }
            }}
          />
        </label>

        {error !== null && <p className="text-[12px] text-danger">{error}</p>}
      </div>
    </Modal>
  );
}

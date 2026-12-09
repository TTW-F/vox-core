import { BrandMark } from './brand-mark';
import { StatusCapsule } from './status-capsule';
import { TabsList, TabsTrigger } from '@/components/ui/tabs';
import { Tooltip } from '@/components/ui/tooltip';
import { cn } from '@/lib/cn';
import { selectConnection, selectSnapshot, useEngine } from '@/store/use-engine';
import type { ConnectionState } from '@/store/engine-store';

const DOT_TONE: Record<ConnectionState, string> = {
  connecting: 'bg-ink-3',
  connected: 'bg-ok',
  degraded: 'bg-warn',
  fault: 'bg-danger',
};

function describeConnection(connection: ConnectionState): string {
  switch (connection) {
    case 'connecting':
      return '正在连接 vc-engine';
    case 'connected':
      return '引擎运行中';
    case 'degraded':
      return '引擎未就绪或音频流已停止';
    case 'fault':
      return '引擎故障 · 查看页面提示';
  }
}

/**
 * 48 px desktop tool bar: brand, one segmented page switch, one live status
 * capsule. The single master switch lives in the shared bottom Dock, never here.
 */
export function TopBar() {
  const connection = useEngine(selectConnection);
  const snapshot = useEngine(selectSnapshot);
  const offline = snapshot === null;
  const aiVoice = snapshot?.capabilities.ai_voice ?? false;

  return (
    <header className="z-10 flex h-12 shrink-0 items-center gap-5 border-b border-line bg-panel px-5">
      <div className="flex shrink-0 items-center gap-2">
        <BrandMark className="text-accent" />
        <span className="text-[14px] font-semibold tracking-[-0.01em] text-ink">vox-core</span>
        <Tooltip label={describeConnection(connection)} side="bottom">
          <button
            type="button"
            aria-label={describeConnection(connection)}
            className="inline-flex h-5 w-4 items-center justify-center rounded-full"
          >
            <span className={cn('h-1.5 w-1.5 rounded-full', DOT_TONE[connection])} />
          </button>
        </Tooltip>
      </div>

      <TabsList>
        <TabsTrigger value="voices">音色库</TabsTrigger>
        <TabsTrigger value="mixer">调音台</TabsTrigger>
        <TabsTrigger value="system">设备与性能</TabsTrigger>
      </TabsList>

      <div className="ml-auto flex min-w-0 shrink-0 items-center gap-2">
        {offline && (
          <Tooltip label="未连接 vc-engine · 启动引擎后重试" side="bottom">
            <span className="inline-flex h-6 items-center gap-1.5 rounded-full border border-line bg-raised px-2.5 text-[10px] leading-none font-medium text-ink-2">
              <span className="h-1.5 w-1.5 rounded-full bg-ink-3" />
              离线
            </span>
          </Tooltip>
        )}
        {!offline && snapshot.run_state === 'Faulted' && (
          <Tooltip label="音频链故障 · 调音台会显示具体原因" side="bottom">
            <span className="inline-flex h-6 items-center gap-1.5 rounded-full border border-danger/25 bg-danger-soft px-2.5 text-[10px] leading-none font-medium text-danger">
              <span className="h-1.5 w-1.5 rounded-full bg-danger" />
              故障
            </span>
          </Tooltip>
        )}
        <StatusCapsule
          bypass={snapshot?.bypass ?? false}
          active={!offline && snapshot.run_state === 'Running'}
          aiEnabled={aiVoice}
        />
      </div>
    </header>
  );
}

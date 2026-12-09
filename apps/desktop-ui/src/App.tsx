import { useEffect, useState } from 'react';
import { MixerPage } from '@/components/mixer/mixer-page';
import { EngineDock } from '@/components/shell/engine-dock';
import { TopBar } from '@/components/shell/top-bar';
import { SystemPage } from '@/components/system/system-page';
import { ConnectingState } from '@/components/ui/loading';
import { Tabs, TabsPanel } from '@/components/ui/tabs';
import { ToastCard, ToastProvider, ToastViewport } from '@/components/ui/toast';
import { TooltipProvider } from '@/components/ui/tooltip';
import { VoicesPage } from '@/components/voices/voices-page';
import { bootstrapEngine, refreshSnapshot, startEngine } from '@/store/engine-actions';
import { isTauriShell } from '@/ipc/client';
import { dismissToast } from '@/store/toast-store';
import { selectFault, selectSnapshot, useEngine, useToasts } from '@/store/use-engine';

const TAB_IDS = ['voices', 'mixer', 'system'] as const;

/** Dev-only deep link (`/?tab=mixer`) so each page can be inspected in isolation. */
function initialTab(): string {
  if (import.meta.env.DEV) {
    const requested = new URLSearchParams(window.location.search).get('tab');
    if (requested !== null && (TAB_IDS as readonly string[]).includes(requested)) return requested;
  }
  return 'voices';
}

export function App() {
  const [tab, setTab] = useState(initialTab);
  const [starting, setStarting] = useState(false);
  const snapshot = useEngine(selectSnapshot);
  const fault = useEngine(selectFault);
  const toasts = useToasts();

  useEffect(() => {
    void bootstrapEngine();
  }, []);

  const launchEngine = async () => {
    setStarting(true);
    await startEngine();
    setStarting(false);
  };

  return (
    <TooltipProvider delayDuration={250}>
      <ToastProvider swipeDirection="right" duration={3000}>
        <Tabs value={tab} onValueChange={setTab} className="flex h-screen w-screen flex-col overflow-hidden bg-canvas">
          <TopBar />
          <main className="workspace-grid min-h-0 flex-1 overflow-x-hidden overflow-y-auto p-5 xl:p-7">
            {snapshot === null ? (
              <ConnectingState
                message={fault?.message}
                code={fault?.code}
                shell={isTauriShell()}
                starting={starting}
                onStart={() => void launchEngine()}
                onRetry={() => void refreshSnapshot()}
              />
            ) : (
              <>
                <TabsPanel value="voices">
                  <VoicesPage />
                </TabsPanel>
                <TabsPanel value="mixer">
                  <MixerPage />
                </TabsPanel>
                <TabsPanel value="system">
                  <SystemPage />
                </TabsPanel>
              </>
            )}
          </main>
          <EngineDock />
          {toasts.map((item) => (
            <ToastCard key={item.id} item={item} onDismiss={dismissToast} />
          ))}
          <ToastViewport />
        </Tabs>
      </ToastProvider>
    </TooltipProvider>
  );
}

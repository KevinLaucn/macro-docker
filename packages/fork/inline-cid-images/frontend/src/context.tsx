import {
  type Accessor,
  createContext,
  createSignal,
  type ParentComponent,
  useContext,
} from 'solid-js';
import type { EmailImageSourceAnalysis } from './analyzer';
import { EmailImageSourceDialog } from './EmailImageSourceButton';

export interface EmailImageSourceAttachment {
  reference_url?: string | null;
  content_id?: string | null;
  sfs_id?: string | null;
  size_bytes?: number | null;
  filename?: string | null;
  mime_type?: string | null;
}

export interface EmailImageSourceMessage {
  db_id?: string | null;
  body_html_sanitized?: string | null;
  body_replyless?: string | null;
  attachments?: EmailImageSourceAttachment[] | null;
}

export interface EmailImageSourceContextValue {
  message: Accessor<EmailImageSourceMessage | null | undefined>;
  openInspector: (analysis: EmailImageSourceAnalysis) => void;
  updateActiveAnalysis: (analysis: EmailImageSourceAnalysis) => void;
}

const EmailImageSourceContext = createContext<
  EmailImageSourceContextValue | undefined
>(undefined);

export interface EmailImageSourceProviderProps {
  message: Accessor<EmailImageSourceMessage | null | undefined>;
}

export const EmailImageSourceProvider: ParentComponent<
  EmailImageSourceProviderProps
> = (props) => {
  const [activeAnalysis, setActiveAnalysis] =
    createSignal<EmailImageSourceAnalysis | null>(null);

  return (
    <EmailImageSourceContext.Provider
      value={{
        message: props.message,
        openInspector: (analysis) => setActiveAnalysis(analysis),
        updateActiveAnalysis: (analysis) => setActiveAnalysis(analysis),
      }}
    >
      {props.children}
      <EmailImageSourceDialog
        analysis={activeAnalysis()}
        message={props.message()}
        onRepaired={(analysis) => setActiveAnalysis(analysis)}
        onClose={() => setActiveAnalysis(null)}
      />
    </EmailImageSourceContext.Provider>
  );
};

export function useEmailImageSourceContext():
  | EmailImageSourceContextValue
  | undefined {
  return useContext(EmailImageSourceContext);
}

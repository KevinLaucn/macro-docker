import {
  type Accessor,
  createContext,
  type ParentComponent,
  useContext,
} from 'solid-js';

export interface EmailImageSourceAttachment {
  reference_url?: string | null;
  content_id?: string | null;
  sfs_id?: string | null;
  size_bytes?: number | null;
  filename?: string | null;
  mime_type?: string | null;
}

export interface EmailImageSourceMessage {
  body_html_sanitized?: string | null;
  body_replyless?: string | null;
  attachments?: EmailImageSourceAttachment[] | null;
}

export interface EmailImageSourceContextValue {
  message: Accessor<EmailImageSourceMessage | null | undefined>;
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
  return (
    <EmailImageSourceContext.Provider value={{ message: props.message }}>
      {props.children}
    </EmailImageSourceContext.Provider>
  );
};

export function useEmailImageSourceContext():
  | EmailImageSourceContextValue
  | undefined {
  return useContext(EmailImageSourceContext);
}

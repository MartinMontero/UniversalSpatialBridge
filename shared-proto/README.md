# shared-proto

Message and data formats shared between the phone apps, the desktop daemon, the cloud
workers and the plugins (capture payloads, pairing handshake, job status). Single
source of truth so each client generates its types from here rather than redefining
them.

Empty until the first vertical slice defines the phone-to-desktop message.

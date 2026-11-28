# kbl

Troca de layout de teclado para i3wm + Polybar (X11), com feedback na hora.
Sem dependências além de `setxkbmap` e, opcionalmente, `notify-send`/`xset`.

## Uso

```
kbl [--short]           mostra o layout atual (BR-abnt2 ou só BR)
kbl next | prev         avança/volta na lista
kbl set <layout> [var]  define um layout específico
kbl list                lista os configurados (* = atual)
kbl -q <comando>        sem notificação/LED
```

## Instalar

```
cargo install --path .
```

## i3

```
bindsym $mod+space exec --no-startup-id ~/.cargo/bin/kbl next
```

## Polybar

```ini
[module/teclado]
type = custom/ipc
hook-0 = ~/.cargo/bin/kbl
initial = 1
label = %output%
click-left = ~/.cargo/bin/kbl next
click-right = ~/.cargo/bin/kbl prev
```

Precisa de `enable-ipc = true` na barra. Após cada troca o `kbl` roda
`polybar-msg action "#teclado.hook.0"` para atualizar o módulo.

## Config (`~/.config/kbl/config`, opcional)

```
layout br abnt2
layout us intl
notify = on
led    = off   # pisca o Scroll Lock: N piscadas = N-ésimo layout
```

Sem o arquivo: `br abnt2` e `us intl`.

## Desenvolvimento

```
cargo test && cargo clippy
```

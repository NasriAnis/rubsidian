Everything below is ordinary Markdown. Back to [[Welcome]].

## Text

You can write **bold**, *italic*, ~~struck~~, ==highlighted== and `inline code`, add a [web link](https://www.rust-lang.org) or a #tag.

## Lists

- Seeds
    - Tomato
    - Basil
- Tools

1. Dig
2. Water
3. Wait

## Quotes

> Keep notes short.
> Link them often.

> [!warning] Mind the frost
> Callouts come in several kinds: note, tip, warning, danger, question and more.

## Code

```rust
// Greets somebody by name.
fn greet(name: &str) -> String {
    let times = 3;
    format!("Hello, {name}!").repeat(times)
}
```

## Math

Formulas sit in the text, like $a^2+b^2=c^2$ or $\frac{n(n+1)}{2}$, or on their own:

$$\int_0^{\infty} e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}$$

$$
|x| = \begin{cases} x & x \ge 0 \\ -x & x < 0 \end{cases}
$$

| Function | Derivative |
| -------- | ---------- |
| $x^n$ | $nx^{n-1}$ |
| $\sin x$ | $\cos x$ |

## Tables

| Plant  | Sow   | Harvest   |
| ------ | ----- | --------- |
| Tomato | March | August    |
| Basil  | April | *all summer* |

---

### Smaller heading
#### Smaller still

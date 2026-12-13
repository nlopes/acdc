# Quoted Multi-line Blocks

<a id="_example"></a>
## Example

<!-- Warning: example blocks not natively supported in Markdown, using blockquote -->
> Intro.
>
> ```
> line one
>
> line two
> ```
>
> - first
> - second

<a id="_quote"></a>
## Quote

> A quote that
> spans two lines.
>
> 1. one
> 2. two
> — Someone

<a id="_sidebar"></a>
## Sidebar

<!-- Warning: sidebar blocks not natively supported in Markdown, using blockquote -->
> ```
> literal one
> literal two
> ```
>
> > verse one\
> > verse two

<a id="_admonition"></a>
## Admonition

<!-- Warning: Note admonitions not natively supported in Markdown, using blockquote with label -->
> **Note**
> Run this:
>
> ```sh
> make
> make install
> ```
>
> <!-- Warning: description lists not natively supported in Markdown, using regular list -->
> - **Term**
>   definition
> - **Other**
>   definition

<a id="_nested"></a>
## Nested

<!-- Warning: example blocks not natively supported in Markdown, using blockquote -->
> > Inner first.
> >
> > Inner second
> > on two lines.

<a id="_in_a_list"></a>
## In a list

- item

    > quoted one
    > quoted two

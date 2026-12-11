//! Lightweight floating overlay dropdown widget for Iced 0.13.

use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::event;
use iced::{mouse, Element, Event, Length, Point, Rectangle, Size, Theme, Vector};

/// A trigger element that anchors a floating `menu` overlay below itself when `is_open` is true.
pub struct AnchoredDropdown<'a, Message> {
    trigger: Element<'a, Message, Theme, iced::Renderer>,
    menu: Option<Element<'a, Message, Theme, iced::Renderer>>,
    on_close: Message,
}

impl<'a, Message> AnchoredDropdown<'a, Message> {
    pub fn new(
        trigger: impl Into<Element<'a, Message, Theme, iced::Renderer>>,
        menu: Option<Element<'a, Message, Theme, iced::Renderer>>,
        on_close: Message,
    ) -> Self {
        Self {
            trigger: trigger.into(),
            menu,
            on_close,
        }
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, iced::Renderer>
    for AnchoredDropdown<'a, Message>
{
    fn size(&self) -> Size<Length> {
        self.trigger.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.trigger
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.trigger.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn children(&self) -> Vec<Tree> {
        if let Some(menu) = &self.menu {
            vec![Tree::new(&self.trigger), Tree::new(menu)]
        } else {
            vec![Tree::new(&self.trigger)]
        }
    }

    fn diff(&self, tree: &mut Tree) {
        if let Some(menu) = &self.menu {
            tree.diff_children(&[&self.trigger, menu]);
        } else {
            tree.diff_children(&[&self.trigger]);
        }
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.trigger
            .as_widget()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        self.trigger.as_widget_mut().on_event(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.trigger.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let menu = self.menu.as_mut()?;
        if tree.children.len() < 2 {
            return None;
        }
        let anchor_bounds = layout.bounds() + translation;
        let _ = renderer;
        Some(overlay::Element::new(Box::new(DropdownOverlay {
            menu,
            tree: &mut tree.children[1],
            anchor_bounds,
            on_close: self.on_close.clone(),
        })))
    }
}

impl<'a, Message: Clone + 'a> From<AnchoredDropdown<'a, Message>>
    for Element<'a, Message, Theme, iced::Renderer>
{
    fn from(dropdown: AnchoredDropdown<'a, Message>) -> Self {
        Self::new(dropdown)
    }
}

struct DropdownOverlay<'a, 'b, Message> {
    menu: &'b mut Element<'a, Message, Theme, iced::Renderer>,
    tree: &'b mut Tree,
    anchor_bounds: Rectangle,
    on_close: Message,
}

impl<'a, 'b, Message: Clone> overlay::Overlay<Message, Theme, iced::Renderer>
    for DropdownOverlay<'a, 'b, Message>
{
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, bounds);
        let node = self.menu.as_widget().layout(self.tree, renderer, &limits);
        let menu_size = node.size();

        let mut x = self.anchor_bounds.x;
        if x + menu_size.width > bounds.width - 8.0 {
            x = (bounds.width - menu_size.width - 8.0).max(8.0);
        } else {
            x = x.max(8.0);
        }

        let below_y = self.anchor_bounds.y + self.anchor_bounds.height + 6.0;
        let y = if below_y + menu_size.height <= bounds.height - 8.0 {
            below_y
        } else {
            let above_y = self.anchor_bounds.y - menu_size.height - 6.0;
            if above_y >= 8.0 {
                above_y
            } else {
                (bounds.height - menu_size.height - 8.0).max(8.0)
            }
        };

        node.move_to(Point::new(x, y))
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let bounds = layout.bounds();
        self.menu
            .as_widget()
            .draw(self.tree, renderer, theme, style, layout, cursor, &bounds);
    }

    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.menu
            .as_widget()
            .operate(self.tree, layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) -> event::Status {
        let menu_bounds = layout.bounds();
        let status = self.menu.as_widget_mut().on_event(
            self.tree,
            event.clone(),
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            &menu_bounds,
        );

        if status == event::Status::Captured {
            return event::Status::Captured;
        }

        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            if let Some(pos) = cursor.position() {
                if menu_bounds.contains(pos) {
                    return event::Status::Ignored;
                }
                if self.anchor_bounds.contains(pos) {
                    return event::Status::Ignored;
                }
            }
            shell.publish(self.on_close.clone());
            return event::Status::Ignored;
        }

        event::Status::Ignored
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.menu
            .as_widget()
            .mouse_interaction(self.tree, layout, cursor, viewport, renderer)
    }
}

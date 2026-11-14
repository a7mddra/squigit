#include "RadialMenu.h"
#include "RadialGeometry.h"
#include "RadialPetal.h"
#include "WindowEffects.h"

#include <QCursor>
#include <QEvent>
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QQmlContext>
#include <QRegion>
#include <QScreen>
#include <QVariantMap>
#include <algorithm>
#include <iostream>

#ifdef Q_OS_WIN
#include <qt_windows.h>
#endif

RadialMenu::RadialMenu(QQmlApplicationEngine *engine, QObject *parent)
    : QObject(parent) {
  qmlRegisterType<RadialPetal>("RadialMenu.Native", 1, 0, "RadialPetal");
  auto *screen = QGuiApplication::screenAt(QCursor::pos());
  if (!screen)
    screen = QGuiApplication::primaryScreen();
  int diameter = 400;
  if (screen) {
    const auto available = screen->availableGeometry();
    diameter = std::min(diameter, std::max(1, std::min(available.width(), available.height()) - 64));
  }
  const QVariantMap config{
      {"diameter", diameter}, {"circle-opacity", 0.45},
      {"button-opacity", 0.75}, {"hover-opacity", 0.85},
      {"inner-radius", RadialGeometry::HoleRadius},
      {"petal-outer-radius", RadialGeometry::OuterRadius - RadialGeometry::OuterRim},
      {"outer-rim", RadialGeometry::OuterRim}};
  auto *context = new QQmlContext(engine->rootContext(), this);
  context->setContextProperty("menuConfig", config);
  context->setContextProperty("menuActions", this);
  QQmlComponent component(engine, QUrl("qrc:/menu/RadialWindow.qml"));
  m_window = qobject_cast<QQuickWindow *>(component.create(context));
  if (!m_window) {
    std::cerr << component.errorString().toStdString() << std::endl;
    return;
  }
  m_window->QObject::setParent(this);
  m_window->installEventFilter(this);
  m_window->create();
  disableWindowAnimations(m_window);
  m_badge = m_window->findChild<QQuickWindow *>(QStringLiteral("hoverBadge"));
  if (m_badge) {
    m_badge->create();
    disableWindowAnimations(m_badge);
  }
  const QPointF center(m_window->width() / 2.0, m_window->height() / 2.0);
  const qreal radius = diameter * RadialGeometry::HoleRadius / RadialGeometry::Size - 1;
  const QRect hole = QRectF(center.x() - radius, center.y() - radius, radius * 2, radius * 2).toRect();
  const QRegion outer(QRect(11, 11, diameter + 2, diameter + 2), QRegion::Ellipse);
  m_window->setMask(outer.subtracted(QRegion(hole, QRegion::Ellipse)));
}

void RadialMenu::show(bool held) {
  if (!m_window)
    return;
  auto *screen = QGuiApplication::screenAt(QCursor::pos());
  if (!screen)
    screen = QGuiApplication::primaryScreen();
  m_held = held;
  m_window->setProperty("heldMode", held);
  if (screen) {
    const auto area = screen->availableGeometry();
    const int diameter = std::min(400, std::max(96, std::min(area.width(), area.height()) - 64));
    m_window->setProperty("diameter", diameter);
    m_window->setScreen(screen);
    const auto pointer = QCursor::pos();
    const int x = std::clamp(pointer.x() - m_window->width() / 2, area.left(), std::max(area.left(), area.right() - m_window->width() + 1));
    const int y = std::clamp(pointer.y() - m_window->height() / 2, area.top(), std::max(area.top(), area.bottom() - m_window->height() + 1));
    m_window->setPosition(x, y);
    const QPointF center(m_window->width() / 2.0, m_window->height() / 2.0);
    const qreal radius = diameter * RadialGeometry::HoleRadius / RadialGeometry::Size - 1;
    const QRect hole = QRectF(center.x() - radius, center.y() - radius, radius * 2, radius * 2).toRect();
    const QRegion outer(QRect(11, 11, diameter + 2, diameter + 2), QRegion::Ellipse);
    m_window->setMask(outer.subtracted(QRegion(hole, QRegion::Ellipse)));
  }
  m_window->show();
  m_window->raise();
  m_window->requestActivate();
#ifdef Q_OS_WIN
  const auto window = reinterpret_cast<HWND>(m_window->winId());
  const DWORD foreground = GetWindowThreadProcessId(GetForegroundWindow(), nullptr);
  const DWORD current = GetCurrentThreadId();
  const bool attached = foreground != 0 && foreground != current && AttachThreadInput(current, foreground, TRUE);
  BringWindowToTop(window);
  SetForegroundWindow(window);
  if (attached)
    AttachThreadInput(current, foreground, FALSE);
#endif
}

void RadialMenu::hideHeld() {
  if (m_held)
    hide();
}

bool RadialMenu::eventFilter(QObject *object, QEvent *event) {
  if (object == m_window && event->type() == QEvent::WindowDeactivate && m_held)
    hide();
  return QObject::eventFilter(object, event);
}

void RadialMenu::hide() {
  if (!m_window)
    return;
  m_held = false;
  m_window->setProperty("heldMode", false);
  if (m_badge) {
    m_badge->setOpacity(0);
    m_badge->hide();
  }
  m_window->setOpacity(0);
  m_window->hide();
}

void RadialMenu::press(const QString &action) {
  emit actionActivated(action);
}

void RadialMenu::playTick() {
  if (m_window && m_window->isVisible())
    emit tickRequested();
}

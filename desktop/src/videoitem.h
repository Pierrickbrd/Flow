#pragma once

#include "player.h"

#include <QQuickFramebufferObject>
#include <QtQml/qqmlregistration.h>

// The picture of a Player, drawn by mpv into the Qt Quick scene, under whatever QML puts on top.
class VideoItem : public QQuickFramebufferObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(Player *player MEMBER m_player NOTIFY playerChanged)

public:
    using QQuickFramebufferObject::QQuickFramebufferObject;

    Renderer *createRenderer() const override;
    Player *player() const { return m_player; }

signals:
    void playerChanged();
    // mpv drops the picture of a file loaded before there is somewhere to draw it: load on this.
    void ready(bool drawable);

private:
    Player *m_player = nullptr;
};

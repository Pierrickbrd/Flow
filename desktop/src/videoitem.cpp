#include "videoitem.h"

#include <mpv/client.h>
#include <mpv/render_gl.h>

#include <QGuiApplication>
#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QQuickOpenGLUtils>
#include <QQuickWindow>

#include <array>

namespace {

void *procAddress(void *, const char *name) // NOSONAR: mpv's signature
{
    return reinterpret_cast<void *>(QOpenGLContext::currentContext()->getProcAddress(name)); // NOSONAR: a function pointer handed to C
}

// Lives on the render thread. `QObject` so that mpv's "a new frame is there" reaches the item
// through a connection Qt cuts by itself when either side goes.
class MpvRenderer : public QObject, public QQuickFramebufferObject::Renderer
{
    Q_OBJECT

public:
    ~MpvRenderer() override
    {
        // Before `m_mpv` lets go: a render context may not outlive its mpv.
        if (m_context)
            mpv_render_context_free(m_context);
    }

    QOpenGLFramebufferObject *createFramebufferObject(const QSize &size) override
    {
        if (!m_context && m_mpv)
            createContext();
        return new QOpenGLFramebufferObject(size); // NOSONAR: Qt takes it
    }

    void synchronize(QQuickFramebufferObject *object) override
    {
        auto *item = static_cast<VideoItem *>(object);
        if (!m_mpv && item->player()) {
            m_mpv = item->player()->handle();
            connect(this, &MpvRenderer::frameReady, item, &QQuickItem::update,
                    Qt::QueuedConnection);
            connect(this, &MpvRenderer::contextMade, item, &VideoItem::ready,
                    Qt::QueuedConnection);
        }
    }

    void render() override
    {
        if (!m_context)
            return;
        QOpenGLFramebufferObject *target = framebufferObject();
        mpv_opengl_fbo fbo{static_cast<int>(target->handle()), target->width(), target->height(), 0};
        std::array<mpv_render_param, 2> params{{{MPV_RENDER_PARAM_OPENGL_FBO, &fbo},
                                                {MPV_RENDER_PARAM_INVALID, nullptr}}};
        mpv_render_context_render(m_context, params.data());
        QQuickOpenGLUtils::resetOpenGLState();
    }

signals:
    void frameReady();
    void contextMade(bool drawable);

private:
    void createContext()
    {
        mpv_opengl_init_params gl{procAddress, nullptr};
        // The display connection is what lets an Intel or AMD chip hand decoded frames to
        // OpenGL without a copy through memory.
        mpv_render_param display{MPV_RENDER_PARAM_INVALID, nullptr};
#if QT_CONFIG(xcb)
        if (auto *x11 = qGuiApp->nativeInterface<QNativeInterface::QX11Application>())
            display = {MPV_RENDER_PARAM_X11_DISPLAY, x11->display()};
#endif
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0) && QT_CONFIG(wayland)
        if (auto *wayland = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>())
            display = {MPV_RENDER_PARAM_WL_DISPLAY, wayland->display()}; // GCOVR_EXCL_LINE: CI draws on X11
#endif
        std::array<mpv_render_param, 4> params{{
            {MPV_RENDER_PARAM_API_TYPE, const_cast<char *>(MPV_RENDER_API_TYPE_OPENGL)},
            {MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &gl},
            display,
            {MPV_RENDER_PARAM_INVALID, nullptr}}};
        if (mpv_render_context_create(&m_context, m_mpv.get(), params.data()) < 0) {
            m_context = nullptr;
            emit contextMade(false);
            return;
        }
        mpv_render_context_set_update_callback(
            m_context,
            [](void *renderer) { emit static_cast<MpvRenderer *>(renderer)->frameReady(); }, // NOSONAR: mpv's
            this);
        emit contextMade(true);
    }

    std::shared_ptr<mpv_handle> m_mpv;
    mpv_render_context *m_context = nullptr;
};

} // namespace

QQuickFramebufferObject::Renderer *VideoItem::createRenderer() const
{
    return new MpvRenderer; // NOSONAR: Qt takes it
}

#include "videoitem.moc"
